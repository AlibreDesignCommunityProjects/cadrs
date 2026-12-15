# Sketch

### ☐ A sketch fillet where a line meets an arc went wrong for a reporter (issue #686)
The issue's screenshot: a 1 mm fillet at such a corner leaves a half circle on the line's
trimmed piece and "Over defined: constraints conflict".

- **Wanted:** the fillet Onshape makes there (the issue's second screenshot).
- **Done when:** the reporter's sketch fillets with no conflict, in a test.
- **Known:** not reproduced. `cadrs_sketch::entity`'s
  `fillet_inside_an_arc_where_a_line_leaves_it` fillets six such corners (inside the arc's
  circle, either arc direction) and solves them with no conflict, so it takes something else in
  the sketch: its other constraints or dimensions.
- **Open:** the sketch itself, which the issue doesn't attach.
