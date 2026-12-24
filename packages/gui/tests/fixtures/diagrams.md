## Review process

A second observer checks the report against the original field notes.

```mermaid
flowchart LR
  Draft[Draft report] --> Review{Check count}
  Review -->|Comments| Revise[Revise report]
  Revise --> Review
  Review -->|Approved| Done([Publish])
```

A reviewer sends the marked draft back to the agent for corrections.

```mermaid
sequenceDiagram
  accTitle: Sending a review to a waiting agent
  accDescr: The reviewer sends comments on the report to the agent.
  participant Agent
  participant Readback
  actor Reviewer
  Agent->>Readback: readback review report.md
  Readback-->>Reviewer: Opens the document
  Reviewer->>Readback: Comments, then sends
  Readback-->>Agent: Feedback
```

Incomplete diagrams stay with the draft.

```mermaid
flowchart TD
  Start[Unclosed label --> End
```

The first count included four species.

```mermaid
pie title Birds by species
  "Sandpipers" : 42
  "Blackbirds" : 18
  "Gulls" : 15
  "Egrets" : 5
```
