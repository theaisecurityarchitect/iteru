# Diagrams in the Mermaid notation

A short example of every kind in the Mermaid notation, to begin with. The
heading is the name of the kind, as the JSON has it. `iteru example pie
--mermaid` prints the one of a kind, in Rust `iteru::mermaid_example("pie")`.
What each kind can do besides is in Mermaid's own manual, and as JSON in
[JSON.md](JSON.md). Sequence diagrams can also be written as ZenUML, and
`data` also as `json` in place of `yaml`.

## flowchart

```mermaid
flowchart LR
  start([Order arrives]) --> check{In stock?}
  check -- yes --> pack[Pack the goods]
  check -- no --> buy[Order from supplier]
  buy --> pack
  subgraph warehouse [Warehouse]
    pack --> ship[Ship]
  end
```

## sequence

```mermaid
sequenceDiagram
  actor User
  participant Server
  participant DB as Database
  User->>+Server: Log in
  Server->>DB: Look up the user
  DB-->>Server: Record
  alt password is right
    Server-->>User: Token
  else password is wrong
    Server-->>User: Error
  end
  deactivate Server
  Note over Server,DB: Same network
```

## er

```mermaid
erDiagram
  CUSTOMER ||--o{ ORDER : places
  ORDER ||--|{ ITEM : contains
  CUSTOMER {
    int id PK
    string name
    string email UK
  }
  ORDER {
    int id PK
    int customer_id FK
    date ordered_on
  }
```

## class

```mermaid
classDiagram
  class Animal {
    <<abstract>>
    +String name
    #int age
    +speak()* String
  }
  class Dog {
    +fetch(item) bool
  }
  Animal <|-- Dog
  Owner "1" --> "0..*" Dog : has
```

## state

```mermaid
stateDiagram-v2
  [*] --> Draft
  Draft --> Review : submit
  Review --> Draft : reject
  Review --> Published : approve
  state Review {
    [*] --> Reading
    Reading --> Decided
  }
  Published --> [*]
```

## pie

```mermaid
pie showData
  title Sales by region
  "North" : 45
  "South" : 35
  "West" : 20
```

## gantt

```mermaid
gantt
  title Project plan
  dateFormat YYYY-MM-DD
  excludes weekends
  section Work
    Concept :done, concept, 2027-01-04, 2w
    Build :active, build, after concept, 6w
  section End
    Test :crit, test, after build, 10d
    Launch :milestone, after test, 0d
```

## xychart

```mermaid
xychart
  title "Visitors and plan"
  x-axis "Month" [Jan, Feb, Mar, Apr]
  y-axis "Thousands" 0 --> 80
  bar "Visitors" [20, 35, 40, 70]
  line "Plan" [25, 30, 45, 60]
```

## quadrant

```mermaid
quadrantChart
  title Which work first
  x-axis Little effort --> Much effort
  y-axis Little use --> Much use
  quadrant-1 Plan
  quadrant-2 Do now
  quadrant-3 Maybe
  quadrant-4 Leave
  Search: [0.3, 0.8]
  New colours: [0.2, 0.3]
  Rewrite: [0.85, 0.4]
```

## radar

```mermaid
radar-beta
  title Grades
  axis m["Math"], s["Science"], e["English"], a["Art"]
  curve ann["Ann"]{85, 90, 70, 60}
  curve bob["Bob"]{65, 70, 90, 85}
  max 100
  min 0
```

## timeline

```mermaid
timeline
  title History of the web
  section Beginnings
    1991 : First website
    1993 : Mosaic : Graphics in pages
  section Growth
    2004 : Social networks
```

## journey

```mermaid
journey
  title My working day
  section Morning
    Make tea: 5: Me
    Travel to work: 2: Me, Colleague
  section Evening
    Go home: 4: Me
```

## packet

```mermaid
packet
  title UDP header
  0-15: "Source port"
  16-31: "Destination port"
  32-47: "Length"
  48-63: "Checksum"
  64-95: "Data"
```

## kanban

```mermaid
kanban
  todo[To do]
    t1[Write the guide]
    t2[Fix the login]@{ ticket: AB-12, assigned: 'Ann', priority: 'High' }
  doing[In progress]
    t3[Design the page]
  done[Done]
    t4[Choose a name]
```

## treemap

```mermaid
treemap-beta
  title Budget
  "Products"
    "Phones": 50
    "Computers": 30
  "Services"
    "Support": 25
    "Training": 10
```

## sankey

```mermaid
sankey-beta
Wages,Budget,3000
Side job,Budget,500
Budget,Rent,1200
Budget,Food,800
Budget,Savings,1500
```

## mindmap

```mermaid
mindmap
  root((Holiday))
    Travel
      Train
      Car
    Packing
      Clothes
      Books
    Budget
```

## gitgraph

```mermaid
gitGraph
  commit id: "Start"
  branch feature
  checkout feature
  commit id: "Work"
  commit id: "Tests"
  checkout main
  commit id: "Fix" type: HIGHLIGHT
  merge feature tag: "v1.0"
```

## requirement

```mermaid
requirementDiagram
  requirement login {
    id: 1
    text: Users log in with a password
    risk: high
    verifymethod: test
  }
  functionalRequirement lockout {
    id: 1.1
    text: Five wrong tries lock the account
    risk: medium
    verifymethod: test
  }
  element login_tests {
    type: test suite
  }
  login - contains -> lockout
  login_tests - verifies -> login
```

## c4

```mermaid
C4Container
  title Online shop
  Person(customer, "Customer", "Buys things")
  System_Boundary(shop, "Shop") {
    Container(web, "Web application", "Rust", "Shows the goods")
    ContainerDb(db, "Database", "PostgreSQL", "Goods and orders")
  }
  System_Ext(pay, "Payment service")
  Rel(customer, web, "Uses", "HTTPS")
  Rel(web, db, "Reads and writes")
  Rel(web, pay, "Charges")
```

## usecase

```mermaid
usecase
  actor Customer
  actor Clerk
  systemBoundary shop["Shop"]
    Order("Place an order")
    Pay("Pay")
    Refund("Give money back")
  end
  Customer --> Order
  Order ..> : include Pay
  Clerk --> Refund
```

## data

```mermaid
yaml
name: shop
version: 3
database:
  host: localhost
  port: 5432
regions:
  - id: eu
    zones: [a, b]
  - id: us
    zones: [a]
```

## agentflow

```mermaid
agentflow TB
  report["Bug report"]@{ shape: input }
  flow repair["Repair"]
    read["Read the code"]@{ shape: task }
    test["Run the tests"]@{ shape: tool }
    read --> test
  end
  good{"All green?"}
  ship["Open a pull request"]@{ shape: action }
  report --> read
  test --> good
  good -- yes --> ship
  good -- no --> read
```

## swimlane

```mermaid
swimlane
  subgraph customer [Customer]
    order[Places the order]
    pay[Pays]
  end
  subgraph sales [Sales]
    check{In stock?}
  end
  subgraph warehouse [Warehouse]
    ship[Ships]
  end
  order --> check
  check -- yes --> pay
  pay --> ship
```

## railroad

```mermaid
railroad-ebnf
  title "Numbers"
  number = sign? digit+ ( "." digit+ )? ;
  sign = "+" | "-" ;
  list = "[" ( number ( "," number )* )? "]" ;
```

## wardley

```mermaid
wardley
  title Tea shop
  anchor Customer [0.95, 0.6]
  component "Cup of tea" [0.8, 0.6]
  component Tea [0.6, 0.8]
  component Kettle [0.4, 0.4]
  component Power [0.15, 0.9]
  Customer -> "Cup of tea"
  "Cup of tea" -> Tea
  "Cup of tea" -> Kettle
  Kettle -> Power
  evolve Kettle 0.65
```

## eventmodeling

```mermaid
eventmodeling
  title Adding to the cart
  tf 01 ui CartPage
  tf 02 cmd AddItem { product: string }
  tf 03 evt Cart.ItemAdded
  tf 04 rmo CartItems { count: number }
  tf 05 ui CartView
```

## cynefin

```mermaid
cynefin
  title Incidents
  clear
    "Restart the service"
  complicated
    "Look at the measurements"
  complex
    "Try an experiment"
  chaotic
    "Call for help"
  complex --> complicated : "Pattern found"
  complicated --> clear : "Written down"
```

## venn

```mermaid
venn
  title "Skills of a team"
  set A["Frontend"]:20
  set B["Backend"]:14
  union A,B["Full stack"]:5
```

## ishikawa

```mermaid
ishikawa
  Website is slow
  People
    Too few developers
  Machines
    Old servers
    Slow disks
  Methods
    No tests for speed
```

## treeview

```mermaid
treeView-beta
  project/
    src/ ## the code
      main.rs
      lib.rs
    README.md
```

## architecture

```mermaid
architecture-beta
  group cloud(cloud)[Private network]
  service web(internet)[Web]
  service api(server)[API] in cloud
  service db(database)[Database] in cloud
  web:R --> L:api
  api:R --> L:db
```

## block

```mermaid
block
  columns 3
  web["Web"] space api["API"]
  space:3
  db[("Database")]:3
  web -- "asks" --> api
  api --> db
```
