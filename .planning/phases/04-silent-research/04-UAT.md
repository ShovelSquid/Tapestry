---
status: testing
phase: 04-silent-research
source: [04-VERIFICATION.md]
started: 2026-10-23T04:33:09Z
updated: 2026-10-23T04:33:09Z
---

## Current Test

number: 1
name: Native stalled-provider feel
expected: |
  With a provider hanging, the window keeps drawing and taking input. The chip shows Searching… for up to the 15 s request timeout, and nothing else changes.
awaiting: user response

## Tests

### 1. Native stalled-provider feel (04-01 backstop, HQ #39(g))
expected: Run on a copy of the research fixture and make a provider hang (for example, cut the network partway through a search), then keep dragging cards and typing. The window keeps drawing and taking input. The chip shows Searching… for up to 15 s, and nothing else changes.
result: [pending]

### 2. Footer at extreme zoom (04-04 backstop, HQ #40(b))
expected: Zoom far in and far out on a suggested card and a kept card. Footer text never draws below 6 pt. Keep, Dismiss and Open link appear only from 9 pt. Nothing overlaps the body.
result: [pending]

### 3. Query follows the whole note (HQ #42(d), design decision)
expected: Decide whether the query should weight the paragraph being written. Today a new-topic paragraph typed into an established note searches the note's old topic.
result: [pending]

### 4. Visual polish (HQ #42(b), #46)
expected: Accept or reject (a) the S-kink at the start of the kept provenance edge, (b) the chip sitting on the Topic frame border, and (c) the dashed edge that passes under the kept card and looks attached to it.
result: [pending]

### 5. No money spent (04-06 judgment-tier prohibition)
expected: Confirm that a user-supplied Tavily key or OPENALEX_API_KEY can't incur charges on a pay-as-you-go account before the 432/429 park takes effect.
result: [pending]

## Summary

total: 5
passed: 0
issues: 0
pending: 5
skipped: 0
blocked: 0

## Gaps
