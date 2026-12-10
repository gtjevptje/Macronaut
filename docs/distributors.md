# Distributor builds

Every copy is built for one distributor. The tag is set at build time:

```powershell
cd crates; $env:MACRONAUT_DISTRIBUTOR = "softpedia"; cargo build --release
```

| Tag | Copy | Star prompts and Star Macronaut |
|---|---|---|
| none, `github` | GitHub releases (the default) | yes |
| `microsoft-store` (`msstore`, `store`) | Microsoft Store | no |
| any other name | that distributor | no |

A copy Windows reports as installed from the Microsoft Store counts as a
Store copy whatever its tag.

Only GitHub copies get the welcome that runs Star Macronaut, the star
question, and Star Macronaut among the examples (also through "Add the
examples" in the library). The other distributors get no star prompt until
they have their own variant: add it in `macronaut-shell/src/distributor.rs`
(`Distributor`) and gate it the way `stars_on_github` gates the GitHub one.
