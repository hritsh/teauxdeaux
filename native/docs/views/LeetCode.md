---
bedroq: view
title: LeetCode
icon: terminal
---
Type a problem as one line: `146 LRU Cache medium design https://leetcode.com/…`. The
difficulty, topic and link are picked out of it. Review asks for at most five a day.

```base
filters:
  and:
    - file.inFolder("LeetCode")
views:
  - type: table
    name: All
    order: [file.name, difficulty, topic, status, next_review, reviews, url]
    sort:
      - property: next_review
        direction: ASC
  - type: kanban
    name: By topic
    order: [difficulty, next_review]
    groupBy: topic
  - type: table
    name: Struggling
    filters:
      and:
        - reviews > 1
        - review_step < 2
    order: [file.name, difficulty, topic, reviews]
```

```bedroq
folder: LeetCode
fields:
  difficulty: [Easy, Medium, Hard]
  topic: [Array, String, Hash, Pointers, Window, Stack, Search, List, Tree, Trie, Heap, Graph, Backtracking, DP, Greedy, Intervals, Math, Bits, Design]
  status: [Todo, Solved, Helped]
  url: url
  next_review: date
  reviews: number
template: |
  ---
  status: Todo
  added: $today
  ---
  ## Idea

  ## Code
  ```python
  ```

  ## Watch out for
stats:
  - label: solved
    count_where: 'status != "Todo"'
  - label: due
    count_where: 'next_review <= today()'
  - label: hard
    count_where: 'difficulty == "Hard"'
review:
  daily_cap: 5
  exclude_where: 'status == "Todo"'
  prompt_fields: [difficulty, topic]
actions:
  - label: Solved
    set: {status: Solved}
  - label: Needed help
    set: {status: Helped}
```
