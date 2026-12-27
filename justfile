# Tools come from .config/mise.toml (`mise install`); rustfmt needs a nightly toolchain.

default:
    @just --list

# Format Rust (nightly rustfmt, for its unstable options) and Markdown.
fmt:
    cargo +nightly fmt --all
    rumdl fmt .

fmt-check:
    cargo +nightly fmt --all -- --check

clippy:
    cargo clippy --all-targets --all-features --locked -- -D warnings

# A binary crate has no doctests, so nextest runs everything.
test:
    cargo nextest run --all-features --locked

# Run the tests and review every changed snapshot.
snapshots:
    cargo insta test --review

# Check that the Rust documentation builds without warnings.
rustdoc:
    RUSTDOCFLAGS='-D warnings' cargo doc --no-deps --document-private-items --locked

deny:
    cargo deny --all-features --config .config/deny.toml check

machete:
    cargo machete

typos:
    typos --config .config/typos.toml

lint-md:
    rumdl check .

# Run every check that works offline.
ci: fmt-check clippy test rustdoc deny machete typos lint-md lint-actions

# Run the fake demo account: no login, a local SMTP server that accepts everything.
demo *args:
    cargo run --locked -- demo {{ args }}

# Record every tape to target/screens/ (needs betamax and vim).
tapes: (build)
    for tape in tapes/*.tape; do betamax run "$tape"; done

# Record one tape, e.g. `just tape compose`.
tape name: (build)
    betamax run tapes/{{ name }}.tape

build:
    cargo build --locked

# Check workflow syntax and security.
lint-actions:
    arbitre --config-file .config/arbitre.yaml
    zizmor --no-progress --strict-collection --persona pedantic .github

# Refresh the published LFS pointers from the demo recordings, two tapes at a time.
record-site: build
    #!/usr/bin/env bash
    set -euo pipefail
    printf '%s\n' inbox find search reply archive colors agenda todo people pictures | xargs -P 2 -I{} betamax run tapes/{}.tape
    for name in {inbox,find,search,reply,archive,colors,agenda,todo,people,pictures}.{mp4,png}; do
        git lfs clean -- "site/$name" < "target/screens/$name" > "target/screens/$name.lfs"
        mv "target/screens/$name.lfs" "site/$name"
    done

# Make a playable copy from either LFS pointers (jj) or a smudged Git checkout.
site:
    #!/usr/bin/env bash
    set -euo pipefail
    mkdir -p target/site
    cp site/*.{html,css,js,svg} target/site/
    for path in site/*.{mp4,png}; do
        git lfs smudge -- "$path" < "$path" > "target/$path"
    done
