## Documentation
* Requirements must not include implementation details.

## Style
* Prefer a functional style.
* Begin function names with verbs, except for tests and trait methods.
* Prefer expect over unwrap to document the invariant.
* Use Rust edition 2024. Do not use mod.rs.

## Tests
* Provider mocks must use responses recorded from real providers.
* Only feature tests are allowed.
* Each feature test corresponds to one user scenario, and each user scenario corresponds to one feature test.
* Name every feature test after its user scenario in snake case, omitting articles. `A user creates a chain` becomes `user_creates_chain`.
