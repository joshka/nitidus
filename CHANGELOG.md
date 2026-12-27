# Changelog
All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.0.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

## [0.2.2](https://github.com/joshka/nitidus/compare/v0.2.1...v0.2.2) - 2026-12-27

### Other

- Use the shared schedule for Actions updates ([#135](https://github.com/joshka/nitidus/pull/135))
- Hold rusqlite at 0.43 until io-pimdir moves ([#134](https://github.com/joshka/nitidus/pull/134))
- Update dependency aqua:casey/just to v1.60.0 ([#133](https://github.com/joshka/nitidus/pull/133))
- *(deps)* update dependency github:jdx/arbitre to v3.1.0 ([#121](https://github.com/joshka/nitidus/pull/121))
- Show 0.3.0 on the site in six recordings ([#131](https://github.com/joshka/nitidus/pull/131))
- Use what JMAP servers offer, and mute threads ([#130](https://github.com/joshka/nitidus/pull/130))
- Add labels, invitations, themes and a finder ([#129](https://github.com/joshka/nitidus/pull/129))
- Read accounts from nitidus's own settings ([#128](https://github.com/joshka/nitidus/pull/128))
- Search every mailbox and reply in place ([#127](https://github.com/joshka/nitidus/pull/127))
- Lay out HTML mail and report spam ([#126](https://github.com/joshka/nitidus/pull/126))
- Keep working without a connection ([#125](https://github.com/joshka/nitidus/pull/125))
- Snooze mail, file it by rules, read conversations ([#124](https://github.com/joshka/nitidus/pull/124))
- Clear the inbox faster from a local copy ([#123](https://github.com/joshka/nitidus/pull/123))
- Publish three demo recordings on a Pages site ([#122](https://github.com/joshka/nitidus/pull/122))
- *(deps)* update rust crate jiff to v1.1.1 ([#120](https://github.com/joshka/nitidus/pull/120))
- Lint workflows with arbitre ([#117](https://github.com/joshka/nitidus/pull/117))
- *(deps)* update mise non-major ([#118](https://github.com/joshka/nitidus/pull/118))
- replace Dependabot with Renovate ([#116](https://github.com/joshka/nitidus/pull/116))
- Replace chrono with jiff ([#115](https://github.com/joshka/nitidus/pull/115))
- *(deps)* bump release-plz/action from 0.5.148 to 0.5.149 ([#105](https://github.com/joshka/nitidus/pull/105))
- *(deps)* bump actions/checkout from 6.1.0 to 7.0.1 ([#102](https://github.com/joshka/nitidus/pull/102))
- *(deps)* bump the cargo-dependencies group across 1 directory with 4 updates ([#113](https://github.com/joshka/nitidus/pull/113))
- *(deps)* bump jdx/mise-action from 5.2.9 to 5.6.2 ([#112](https://github.com/joshka/nitidus/pull/112))
- Make Cargo wait a week before using new releases ([#108](https://github.com/joshka/nitidus/pull/108))
- *(deps)* update serde_json and replace yanked crates ([#109](https://github.com/joshka/nitidus/pull/109))

## [0.2.1](https://github.com/joshka/nitidus/compare/v0.2.0...v0.2.1) - 2026-11-27

### Other

- Add a compact mode to the message list
- Install betamax through mise
- Keep personal workflow out of the agent guide ([#98](https://github.com/joshka/nitidus/pull/98))

## [0.2.0](https://github.com/joshka/nitidus/compare/v0.1.8...v0.2.0) - 2026-11-27

### Added

- [**breaking**] reimagine nitidus on himalaya 3

### Other

- a README screenshot tape with a transparent background
- update dependencies to their latest versions
- add a screenshot and the tour to the README
- run checks from in-repo workflows with locked actions
- say the source is shared for ideas, not contributions
- check the new minimum Rust version, 1.100
- roadmap and decisions; local plans and overrides ignored
- unit tests per module, rstest tables and insta buffer snapshots
- review pass: coherent modules, small functions, data as tables
- update edition to 2024 ([#91](https://github.com/joshka/nitidus/pull/91))

## [0.1.8](https://github.com/joshka/nitidus/compare/v0.1.7...v0.1.8) - 2024-03-12

### Other
- *(deps)* bump clap from 4.4.18 to 4.5.2 ([#28](https://github.com/joshka/nitidus/pull/28))
- *(deps)* bump codecov/codecov-action from 3 to 4 ([#14](https://github.com/joshka/nitidus/pull/14))
- *(deps)* bump tokio from 1.35.1 to 1.36.0 ([#16](https://github.com/joshka/nitidus/pull/16))
- *(deps)* bump the cargo group across 1 directories with 1 update ([#21](https://github.com/joshka/nitidus/pull/21))

## [0.1.7](https://github.com/joshka/nitidus/compare/v0.1.6...v0.1.7) - 2024-02-13

### Other
- *(deps)* bump ratatui from 0.25.0 to 0.26.1 ([#18](https://github.com/joshka/nitidus/pull/18))
- *(deps)* bump serde_with from 3.5.1 to 3.6.1 ([#19](https://github.com/joshka/nitidus/pull/19))

## [0.1.6](https://github.com/joshka/nitidus/compare/v0.1.5...v0.1.6) - 2024-01-30

### Other
- *(deps)* bump serde from 1.0.195 to 1.0.196 ([#11](https://github.com/joshka/nitidus/pull/11))
- *(deps)* bump figment from 0.10.13 to 0.10.14 ([#12](https://github.com/joshka/nitidus/pull/12))

## [0.1.5](https://github.com/joshka/nitidus/compare/v0.1.4...v0.1.5) - 2024-01-25

### Other
- Create ci.yml
- *(deps)* bump clap from 4.4.13 to 4.4.18 ([#9](https://github.com/joshka/nitidus/pull/9))
- *(deps)* bump tui-logger from 0.10.0 to 0.10.1 ([#8](https://github.com/joshka/nitidus/pull/8))
- *(deps)* bump serde_with from 3.4.0 to 3.5.1 ([#7](https://github.com/joshka/nitidus/pull/7))
- Create dependabot.yml

## [0.1.4](https://github.com/joshka/nitidus/compare/v0.1.3...v0.1.4) - 2024-01-09

### Added
- init config, logging, error handling better

### Fixed
- Use NITIDUS_ prefix for environment variables

## [0.1.3](https://github.com/joshka/nitidus/compare/v0.1.2...v0.1.3) - 2023-12-15

### Other
- Bump zerocopy from 0.7.29 to 0.7.31

## [0.1.2](https://github.com/joshka/nitidus/compare/v0.1.1...v0.1.2) - 2023-12-07

### Other
- cleanup tokio in cargo and fix some lints

## [0.1.1](https://github.com/joshka/nitidus/compare/v0.1.0...v0.1.1) - 2023-12-07

### Other
- Add release-plz
- UI tweaks
- add author for cargo.toml
- add demo to readme
- initial implementation
