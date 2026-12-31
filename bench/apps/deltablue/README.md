# DeltaBlue

An incremental constraint solver. Constraints tie variables together, each
with a strength; when one is added or taken away, only what changes is worked
out again. It measures small objects that point at each other, lists that
grow, and choices that depend on data.

The algorithm is by Bjorn Freeman-Benson, John Maloney and Alan Borning
(1990). These versions are written afresh from its published description, with
the two usual problems: a chain of equal variables, and pairs of variables
tied by a scale and an offset.

Every language keeps the variables, the constraints, their lists and the order
in which they are visited. A link is a pointer, a reference or a number,
whichever is best there. The four kinds of constraint are classes in some
languages, and one structure with a kind in the others.
