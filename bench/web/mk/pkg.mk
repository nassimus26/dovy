const Package = pkg.Package(
    name: "web",
    mk: "0.16",
    bins: [pkg.Bin(name: "web", root: "src", subsystem: "console")],
    deps: [pkg.Dep(name: "pg", kit: "pg")],
)
