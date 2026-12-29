---
bedroq: view
title: Job Applications
icon: briefcase
---
One note per application. Drag a card to move it on.

```base
filters:
  and:
    - file.inFolder("Applications")
views:
  - type: kanban
    name: Pipeline
    order: [role, applied, next_step]
    groupBy: status
  - type: table
    name: Table
    order: [file.name, role, status, applied, next_step, url]
    sort:
      - property: applied
        direction: DESC
  - type: list
    name: Gone quiet
    filters:
      and:
        - status == "Applied"
        - next_step < today()
    order: [file.name, applied]
```

```bedroq
folder: Applications
fields:
  status: [Saved, Applied, OA, Interview, Offer, Rejected]
  role: text
  applied: date
  next_step: date
  url: url
template: |
  ---
  status: Saved
  applied:
  next_step: $today+7d
  ---
  ## Notes
stats:
  - label: applied
    count_where: 'status != "Saved"'
  - label: interviews
    count_where: 'status == "Interview"'
actions:
  - label: Applied today
    set: {applied: $today}
```
