//! Reads entity relationship diagrams: `erDiagram`.

use std::collections::HashMap;

use super::{Cursor, accessibility, excerpt, unquote};
use crate::error::{Error, Result};
use crate::limits::Limits;
use crate::model::{
    Attribute, AttributeKey, Cardinality, Diagram, Direction, Entity, Er, Meta, Relationship, Style,
};

struct Parser<'a, 'c> {
    c: &'c mut Cursor<'a>,
    limits: &'c Limits,
    er: Er,
    index: HashMap<String, usize>,
    rows: usize,
}

/// Cardinalities written in words, longest first.
const WORDS: &[(&str, Cardinality)] = &[
    ("one or zero", Cardinality::ZeroOrOne),
    ("zero or one", Cardinality::ZeroOrOne),
    ("one or more", Cardinality::OneOrMore),
    ("one or many", Cardinality::OneOrMore),
    ("zero or more", Cardinality::ZeroOrMore),
    ("zero or many", Cardinality::ZeroOrMore),
    ("many(1)", Cardinality::OneOrMore),
    ("many(0)", Cardinality::ZeroOrMore),
    ("only one", Cardinality::ExactlyOne),
    ("1+", Cardinality::OneOrMore),
    ("0+", Cardinality::ZeroOrMore),
    ("1", Cardinality::ExactlyOne),
];

impl<'a> Parser<'a, '_> {
    fn entity(&mut self, id: &str) -> Result<usize> {
        if let Some(&i) = self.index.get(id) {
            return Ok(i);
        }
        Limits::check(
            "the number of entities",
            self.er.entities.len() + 1,
            self.limits.max_nodes,
        )?;
        self.index.insert(id.to_string(), self.er.entities.len());
        self.er.entities.push(Entity {
            id: id.to_string(),
            ..Entity::default()
        });
        Ok(self.er.entities.len() - 1)
    }

    /// Reads an entity name: a word or a text in quotes.
    fn name(&mut self) -> Result<Option<String>> {
        if self.c.starts_with("\"") {
            let at = self.c.pos();
            self.c.bump();
            let rest = self.c.rest();
            let Some(end) = rest.find('"').filter(|e| !rest[..*e].contains('\n')) else {
                return Err(Error::input(
                    self.c
                        .problem_at(at, "the name in quotes is not closed")
                        .hint("end it with \""),
                ));
            };
            let name = rest[..end].to_string();
            self.c.set_pos(self.c.pos() + end + 1);
            return Ok(Some(name));
        }
        let rest = self.c.rest();
        let mut end = 0;
        let mut chars = rest.char_indices().peekable();
        while let Some((i, ch)) = chars.next() {
            let ok = ch.is_alphanumeric()
                || ch == '_'
                || (ch == '-'
                    && i > 0
                    && chars
                        .peek()
                        .is_some_and(|(_, n)| n.is_alphanumeric() || *n == '_'))
                || (ch == '.'
                    && i > 0
                    && chars
                        .peek()
                        .is_some_and(|(_, n)| n.is_alphanumeric() || *n == '_'));
            if !ok {
                break;
            }
            end = i + ch.len_utf8();
        }
        if end == 0 {
            return Ok(None);
        }
        self.c.set_pos(self.c.pos() + end);
        Ok(Some(rest[..end].to_string()))
    }

    /// Reads the left or right mark of a relationship if one is here.
    fn mark(&mut self, left: bool) -> Option<Cardinality> {
        let table: &[(&str, Cardinality)] = if left {
            &[
                ("|o", Cardinality::ZeroOrOne),
                ("||", Cardinality::ExactlyOne),
                ("}o", Cardinality::ZeroOrMore),
                ("}|", Cardinality::OneOrMore),
            ]
        } else {
            &[
                ("o|", Cardinality::ZeroOrOne),
                ("||", Cardinality::ExactlyOne),
                ("o{", Cardinality::ZeroOrMore),
                ("|{", Cardinality::OneOrMore),
            ]
        };
        for (s, card) in table {
            if self.c.eat(s) {
                return Some(*card);
            }
        }
        for (s, card) in WORDS {
            if self.c.starts_with(s) {
                let after = self.c.rest()[s.len()..].chars().next();
                if after.is_none_or(char::is_whitespace) {
                    self.c.eat(s);
                    return Some(*card);
                }
            }
        }
        None
    }

    fn classes(&mut self, entity: usize) -> Result<()> {
        while self.c.eat(":::") {
            loop {
                let class = self
                    .c
                    .take_while(|c| c.is_alphanumeric() || c == '_' || c == '-')
                    .to_string();
                if class.is_empty() {
                    return self.c.fail("a class name is missing after :::", None);
                }
                let e = &mut self.er.entities[entity];
                if !e.classes.contains(&class) && e.classes.len() < 32 {
                    e.classes.push(class);
                }
                if !self.c.eat(",") {
                    break;
                }
            }
        }
        Ok(())
    }

    fn attributes(&mut self, entity: usize, open_at: usize) -> Result<()> {
        loop {
            self.c.skip_blank();
            if self.c.at_end() {
                return Err(Error::input(
                    self.c
                        .problem_at(open_at, "the attributes that start with { are not closed")
                        .hint("end them with }"),
                ));
            }
            if self.c.eat("}") {
                return Ok(());
            }
            let at = self.c.pos();
            let line = self.c.rest();
            // The row ends at the line end or at a } that is not in quotes.
            let mut quoted = false;
            let end = line
                .bytes()
                .position(|b| {
                    if b == b'"' {
                        quoted = !quoted;
                    }
                    b == b'\n' || (b == b'}' && !quoted)
                })
                .unwrap_or(line.len());
            let line = &line[..end];
            self.c.set_pos(at + line.len());
            // A remark in quotes ends the row.
            let (head, comment) = match line.find('"') {
                Some(q) => {
                    let tail = &line[q + 1..];
                    let Some(end) = tail.rfind('"') else {
                        return Err(Error::input(
                            self.c
                                .problem_at(at + q, "the remark in quotes is not closed")
                                .hint("end it with \""),
                        ));
                    };
                    (&line[..q], Some(tail[..end].to_string()))
                }
                None => (line, None),
            };
            let mut words = head.split_whitespace();
            let (Some(ty), Some(name)) = (words.next(), words.next()) else {
                return Err(Error::input(
                    self.c
                        .problem_at(at, format!("cannot read the attribute \"{}\"", excerpt(line.trim())))
                        .hint("an attribute is a type and a name, then perhaps PK, FK or UK and a remark in quotes: string name PK \"remark\""),
                ));
            };
            let mut keys = Vec::new();
            for word in words.flat_map(|w| w.split(',')).filter(|w| !w.is_empty()) {
                match AttributeKey::parse(word) {
                    Some(k) => {
                        if !keys.contains(&k) {
                            keys.push(k);
                        }
                    }
                    None => {
                        return Err(Error::input(
                            self.c
                                .problem_at(at, format!("\"{}\" is not a key", excerpt(word)))
                                .hint("after the name come PK, FK or UK, separated by commas, and a remark in quotes"),
                        ));
                    }
                }
            }
            self.rows += 1;
            Limits::check(
                "the number of attributes",
                self.rows,
                self.limits.max_nodes.saturating_mul(10),
            )?;
            for text in [ty, name].into_iter().chain(comment.as_deref()) {
                Limits::check(
                    "the length of a label in characters",
                    text.chars().count(),
                    self.limits.max_label_chars,
                )?;
            }
            self.er.entities[entity].attributes.push(Attribute {
                ty: ty.to_string(),
                name: name.to_string(),
                keys,
                comment,
            });
        }
    }

    fn end_of_line(&mut self) -> Result<()> {
        self.c.skip_space();
        if self.c.at_line_end() {
            return Ok(());
        }
        let found = excerpt(self.c.rest());
        Err(Error::input(
            self.c
                .problem(format!("cannot read \"{found}\" here"))
                .hint("a relationship looks like CUSTOMER ||--o{ ORDER : places"),
        ))
    }

    fn statement(&mut self, meta: &mut Meta) -> Result<()> {
        if accessibility(self.c, meta)? {
            return Ok(());
        }
        let start = self.c.pos();
        if self.c.eat_word("direction") {
            self.c.skip_space();
            let word = self.c.take_while(|c| c.is_ascii_alphabetic());
            let Some(d) = Direction::parse(word) else {
                return self.c.fail(
                    format!("\"{}\" is not a direction", excerpt(word)),
                    Some("one of TB, BT, LR, RL"),
                );
            };
            self.er.direction = Some(d);
            return self.end_of_line();
        }
        for keyword in ["classDef", "class", "style"] {
            if self.c.eat_word(keyword) {
                self.c.skip_space();
                if self.c.at_line_end()
                    || self.c.starts_with("{")
                    || self.c.starts_with("|")
                    || self.c.starts_with("}")
                {
                    // An entity may be called "class" or "style".
                    self.c.set_pos(start);
                    break;
                }
                // And then it may be the start of a relationship.
                let line = self.c.rest();
                let line = &line[..line.find('\n').unwrap_or(line.len())];
                let head = &line[..line.find(':').unwrap_or(line.len())];
                if ["--", "..", " to "].iter().any(|mark| head.contains(mark)) {
                    self.c.set_pos(start);
                    break;
                }
                let names = self.c.take_while(|c| !c.is_whitespace()).to_string();
                let rest = self.c.take_line().trim().trim_end_matches(';');
                for name in names
                    .split(',')
                    .filter(|n| !n.is_empty())
                    .take(self.limits.max_nodes)
                {
                    match keyword {
                        "classDef" => {
                            Limits::check(
                                "the number of classes",
                                self.er.classes.len() + 1,
                                self.limits.max_nodes,
                            )?;
                            self.er
                                .classes
                                .entry(name.to_string())
                                .or_default()
                                .apply(&Style::from_css(rest));
                        }
                        "class" => {
                            let i = self.entity(name)?;
                            for class in rest.split([',', ' ']).filter(|c| !c.is_empty()).take(32) {
                                let e = &mut self.er.entities[i];
                                if !e.classes.iter().any(|c| c == class) && e.classes.len() < 32 {
                                    e.classes.push(class.to_string());
                                }
                            }
                        }
                        _ => {
                            let i = self.entity(name)?;
                            self.er.entities[i].style.apply(&Style::from_css(rest));
                        }
                    }
                }
                return Ok(());
            }
        }
        let Some(name) = self.name()? else {
            let found = excerpt(self.c.rest());
            return Err(Error::input(
                self.c
                    .problem(format!("expected the name of an entity, found \"{found}\""))
                    .hint("names are made of letters, digits, _ and -; put other names in quotes"),
            ));
        };
        let from = self.entity(&name)?;
        // An alias: NAME[Shown text]
        if self.c.starts_with("[") {
            let at = self.c.pos();
            self.c.bump();
            let rest = self.c.rest();
            let Some(end) = rest.find(']').filter(|e| !rest[..*e].contains('\n')) else {
                return Err(Error::input(
                    self.c
                        .problem_at(at, "the text that starts with [ is not closed")
                        .hint("end it with ]"),
                ));
            };
            self.er.entities[from].label = Some(unquote(&rest[..end]).to_string());
            self.c.set_pos(self.c.pos() + end + 1);
        }
        self.classes(from)?;
        self.c.skip_space();
        if self.c.starts_with("{") {
            let at = self.c.pos();
            self.c.bump();
            return self.attributes(from, at);
        }
        if self.c.at_line_end() {
            return Ok(());
        }
        // A relationship.
        let mark_at = self.c.pos();
        let bad = |p: &Self| {
            Error::input(
                p.c.problem_at(mark_at, format!("cannot read the relationship \"{}\"", excerpt(p.c.line_from(mark_at))))
                    .hint("a relationship looks like CUSTOMER ||--o{ ORDER : places; the ends are |o, ||, }o, }| on the left and o|, ||, o{, |{ on the right, joined by -- or .."),
            )
        };
        let Some(from_card) = self.mark(true) else {
            return Err(bad(self));
        };
        self.c.skip_space();
        let identifying = if self.c.eat("--") {
            true
        } else if self.c.eat("..")
            || self.c.eat(".-")
            || self.c.eat("-.")
            || self.c.eat_word("optionally to")
        {
            false
        } else if self.c.eat_word("to") {
            true
        } else {
            return Err(bad(self));
        };
        self.c.skip_space();
        let Some(to_card) = self.mark(false) else {
            return Err(bad(self));
        };
        self.c.skip_space();
        let Some(other) = self.name()? else {
            return Err(Error::input(
                self.c
                    .problem("the second entity of the relationship is missing")
                    .hint("write it like CUSTOMER ||--o{ ORDER : places"),
            ));
        };
        let to = self.entity(&other)?;
        self.classes(to)?;
        self.c.skip_space();
        let mut label = String::new();
        if self.c.eat(":") {
            label = unquote(self.c.take_line()).to_string();
            Limits::check(
                "the length of a label in characters",
                label.chars().count(),
                self.limits.max_label_chars,
            )?;
        }
        Limits::check(
            "the number of relationships",
            self.er.relationships.len() + 1,
            self.limits.max_edges,
        )?;
        self.er.relationships.push(Relationship {
            from: self.er.entities[from].id.clone(),
            to: self.er.entities[to].id.clone(),
            from_cardinality: from_card,
            to_cardinality: to_card,
            identifying,
            label,
        });
        self.end_of_line()
    }
}

pub(super) fn parse(c: &mut Cursor<'_>, meta: &mut Meta, limits: &Limits) -> Result<Diagram> {
    c.eat_word("erDiagram");
    let mut p = Parser {
        c,
        limits,
        er: Er::default(),
        index: HashMap::new(),
        rows: 0,
    };
    loop {
        p.c.skip_blank();
        if p.c.at_end() {
            break;
        }
        p.statement(meta)?;
    }
    Ok(Diagram::Er(p.er))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Document;

    fn er(src: &str) -> Er {
        match crate::parse::parse(src, &Limits::default()) {
            Ok(Document {
                diagram: Diagram::Er(e),
                ..
            }) => e,
            other => panic!("{other:?}"),
        }
    }

    fn problem(src: &str) -> crate::error::Problem {
        crate::parse::parse(src, &Limits::default())
            .unwrap_err()
            .problems()[0]
            .clone()
    }

    #[test]
    fn entities_attributes_and_relationships() {
        let e = er(
            "erDiagram\n direction LR\n CUSTOMER ||--o{ ORDER : places\n ORDER ||--|{ LINE-ITEM : contains\n CUSTOMER }|..|{ DELIVERY-ADDRESS : \"uses often\"\n CUSTOMER {\n  string name PK \"The name\"\n  int age\n  varchar(255) email UK, FK\n }\n p[Person] {\n  string id\n }\n \"Quoted name\" |o--o| p : knows\n LONELY\n A one or more optionally to zero or more B : verbal\n C only one to 1+ D\n classDef hot fill:#f00\n CUSTOMER:::hot\n class ORDER hot\n style LONELY stroke:#00f",
        );
        assert_eq!(e.direction, Some(Direction::Lr));
        let ids: Vec<&str> = e.entities.iter().map(|x| x.id.as_str()).collect();
        assert_eq!(
            ids,
            [
                "CUSTOMER",
                "ORDER",
                "LINE-ITEM",
                "DELIVERY-ADDRESS",
                "p",
                "Quoted name",
                "LONELY",
                "A",
                "B",
                "C",
                "D"
            ]
        );
        let c = &e.entities[0];
        assert_eq!(c.attributes.len(), 3);
        assert_eq!(c.attributes[0].keys, [AttributeKey::Pk]);
        assert_eq!(c.attributes[0].comment.as_deref(), Some("The name"));
        assert_eq!(c.attributes[2].ty, "varchar(255)");
        assert_eq!(c.attributes[2].keys, [AttributeKey::Uk, AttributeKey::Fk]);
        assert_eq!(c.classes, ["hot"]);
        assert_eq!(e.entities[1].classes, ["hot"]);
        assert_eq!(e.entities[4].label.as_deref(), Some("Person"));
        assert!(e.entities[6].style.stroke.is_some());
        let r = &e.relationships[0];
        assert_eq!(
            (r.from_cardinality, r.to_cardinality, r.identifying),
            (Cardinality::ExactlyOne, Cardinality::ZeroOrMore, true)
        );
        assert_eq!(r.label, "places");
        let r = &e.relationships[2];
        assert_eq!(
            (r.from_cardinality, r.to_cardinality, r.identifying),
            (Cardinality::OneOrMore, Cardinality::OneOrMore, false)
        );
        assert_eq!(r.label, "uses often");
        let r = &e.relationships[3];
        assert_eq!(
            (r.from_cardinality, r.to_cardinality),
            (Cardinality::ZeroOrOne, Cardinality::ZeroOrOne)
        );
        let r = &e.relationships[4];
        assert_eq!(
            (r.from_cardinality, r.to_cardinality, r.identifying),
            (Cardinality::OneOrMore, Cardinality::ZeroOrMore, false)
        );
        let r = &e.relationships[5];
        assert_eq!(
            (r.from_cardinality, r.to_cardinality, r.identifying),
            (Cardinality::ExactlyOne, Cardinality::OneOrMore, true)
        );
    }

    #[test]
    fn errors_say_where_and_how() {
        let p = problem("erDiagram\n A ||--o{ B : x\n C {\n  string name\n");
        assert_eq!((p.line, p.column), (3, 4));
        assert!(p.message.contains("not closed"));

        let p = problem("erDiagram\n A |--o{ B");
        assert_eq!((p.line, p.column), (2, 4));
        assert!(p.message.contains("relationship"));

        let p = problem("erDiagram\n A {\n  string\n }");
        assert!(p.message.contains("attribute"));

        let p = problem("erDiagram\n A {\n  string name XX\n }");
        assert!(p.message.contains("not a key"));

        let p = problem("erDiagram\n A ||--o{");
        assert!(p.message.contains("second entity"));
    }
}
