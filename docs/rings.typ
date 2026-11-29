#set page(width: 297mm, height: auto, margin: 14mm)
#set text(size: 9.5pt)
#set par(justify: false)
#show raw.where(block: true): it => block(fill: luma(248), inset: 8pt, radius: 3pt, width: 100%, text(size: 7.6pt, it))
#import "@preview/cetz:0.3.4"

= `Sampling::Rings` — a point's nodes on rings

Read off `gmaps_optimal_placement_sources/src/lattice.rs`. Every number below is computed at render from
the counts in `layouts`, at step $s = 1$, out to ring 5.

A point that says `rings` stands on a node at its centre — the target's `at` for a ranking — and on rings
around it. Each node is still asked as the square lattice's are: the sweep restricts to a tile of side $s$
around it, the probe and a ranking bias to radius $s slash sqrt(pi)$ from it.

```
  ring k: radius k·s, c_k nodes at angles 2πj/c_k from east, j = 0 … c_k − 1
  on a ring       gap 2k·sin(π/c_k)·s      s when c_k ≈ 2πk
  between rings   gap ≥ s                  the radial step, whatever c_k
  so c_k growing slower than 2πk opens the ring gaps outward,
  and faster crowds a ring while the radial gap stays s
```

#let K = 5
#let layouts = (
  ("6k", range(1, K + 1).map(k => 6 * k)),
  ("6, +11, +10, …", (6, 17, 27, 36, 44)),
  ("6, +10, +8, …", (6, 16, 24, 30, 34)),
  ("doubling", range(1, K + 1).map(k => 6 * calc.pow(2, k - 1))),
)
#let nodes(counts) = (
  ((0, 0., 0.),)
    + counts
      .enumerate()
      .map(((i, c)) => {
        let k = i + 1
        range(c).map(j => (k, k * calc.cos(2 * calc.pi * j / c), k * calc.sin(2 * calc.pi * j / c)))
      })
      .flatten()
      .chunks(3)
)
#let d(a, b) = calc.sqrt(calc.pow(a.at(1) - b.at(1), 2) + calc.pow(a.at(2) - b.at(2), 2))
#let stats(v) = {
  let m = v.sum() / v.len()
  (min: calc.min(..v), max: calc.max(..v), cv: calc.sqrt(v.map(x => calc.pow(x - m, 2)).sum() / v.len()) / m)
}
#let measure(counts) = {
  let ns = nodes(counts)
  let rings = range(K + 2).map(k => ns.filter(n => n.at(0) == k))
  let ring(k) = rings.at(k)
  // a node's nearest is on its own ring or one either side
  let nn = ns.map(a => calc.min(..range(calc.max(a.at(0) - 1, 0), a.at(0) + 2).map(ring).flatten().chunks(3).filter(b => b != a).map(b => d(a, b))))
  let chord = counts.enumerate().map(((i, c)) => 2 * (i + 1) * calc.sin(calc.pi / c))
  let between = ns.filter(n => n.at(0) > 0).map(a => calc.min(..ring(a.at(0) - 1).map(b => d(a, b))))
  // the largest gap a point inside ring K − ½ is from a node, on a 0.1 grid; its nearest is on the rings either side, at the angles either side
  let at(k, j) = if k == 0 { (0, 0., 0.) } else {
    let c = counts.at(k - 1)
    (k, k * calc.cos(2 * calc.pi * j / c), k * calc.sin(2 * calc.pi * j / c))
  }
  let cover = range(-45, 46)
    .map(x => range(-45, 46).map(y => (x / 10, y / 10)))
    .flatten()
    .chunks(2)
    .filter(p => calc.sqrt(p.at(0) * p.at(0) + p.at(1) * p.at(1)) <= K - 0.5)
    .map(p => {
      let r = calc.sqrt(p.at(0) * p.at(0) + p.at(1) * p.at(1))
      let t = calc.rem(calc.atan2(p.at(0), p.at(1)).rad() + 2 * calc.pi, 2 * calc.pi)
      let near = (calc.floor(r), calc.floor(r) + 1)
        .map(k => if k == 0 { (at(0, 0),) } else {
          let j = calc.floor(t / (2 * calc.pi) * counts.at(k - 1))
          (at(k, j), at(k, j + 1))
        })
        .flatten()
        .chunks(3)
      calc.min(..near.map(n => d((0, ..p), n)))
    })
  (ns: ns, nn: stats(nn), chord: stats(chord), between: stats(between), cover: calc.max(..cover))
}
#let measured = layouts.map(((name, counts)) => (name, counts, measure(counts)))
#let f(x) = str(calc.round(x, digits: 3))
#let winner = "6k"

== The four layouts, out to ring #K

#grid(columns: 4, gutter: 6mm, ..measured.map(((name, counts, m)) => align(center, {
    cetz.canvas(length: 6.2mm, {
      import cetz.draw: *
      for k in range(1, K + 1) { circle((0, 0), radius: k, stroke: 0.3pt + luma(200)) }
      for n in m.ns { circle((n.at(1), n.at(2)), radius: 0.09, fill: if name == winner { rgb("#c0392b") } else { black }, stroke: none) }
    })
    [*#name* \ #counts.map(str).join(", ") — #m.ns.len() nodes]
  })))

== How uneven the gap to the nearest node gets, in $s$

#table(
  columns: 9,
  align: (left,) + (right,) * 8,
  stroke: 0.3pt + luma(180),
  table.header([layout], [nodes], [nearest min], [nearest max], [nearest CV], [on a ring], [between rings], [between CV], [cover]),
  ..measured
    .map(((name, counts, m)) => (
      if name == winner { strong(name) } else { name },
      str(m.ns.len()),
      f(m.nn.min),
      f(m.nn.max),
      f(m.nn.cv),
      f(m.chord.min) + " – " + f(m.chord.max),
      f(m.between.min) + " – " + f(m.between.max),
      f(m.between.cv),
      f(m.cover),
    ))
    .flatten(),
)

_nearest_: every node's distance to its nearest other node. _on a ring_: the gap between neighbours on one ring.
_between rings_: a node's distance to the nearest node on the ring inside it. _cover_: the farthest a point
inside ring #(K - 0.5) is from every node, which is what a tile or a bias circle has to reach.

The cover is about the same for all four: the radial step $s$ bounds it, whatever is put on a ring. What the
extra nodes of the other three buy is a ring denser than the gap to the next one, so the nearest gap swings
between the ring's and the radial one. #winner keeps both at about $s$ — on a ring $2k sin(pi slash 6k) s in [s, pi s slash 3]$ —
which is the spacing of the square lattice a city stands on, at #measured.at(0).at(2).ns.len() nodes against
the #(measured.map(m => m.at(2).ns.len()).slice(1).map(str).join(", ")) of the others.
