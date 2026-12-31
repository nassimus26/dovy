# CD, collisions between aircraft

Finds where 500 aircraft come within one unit of each other, over 200 frames
of a radar. It measures red-black trees, recursion, vectors of three numbers,
and many small objects that live for one frame.

It is the Collision Detector of Purdue University, shortened by Apple for
JavaScript. These versions come from the one in
[Are We Fast Yet?](https://github.com/smarr/are-we-fast-yet), and stay under
its BSD license (`LICENSE` in this directory).

What was changed:

- written for each language, with its own lists and one red-black tree;
- languages with values keep the nodes of a tree in a list, by number, and use
  the memory of a frame again for the next one;
- no aircraft ever leaves, so the removal from the tree, which the original
  has but never runs here, is left out;
- the two interval tests of a voxel are written once, for one axis;
- the size counts whole simulations;
- the output has a check of every pair found and the sum of the places, not
  only their number.

One simulation finds 14484 collisions, as the original does with 500 or 1000
aircraft.
