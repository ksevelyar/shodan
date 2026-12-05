## Documentation
* Requirements must not include implementation details.

## Style
* prefer functional style
* don't use abbreviations or comments, use semantic names instead
* functions should start from verbs, unless tests or traits
* prefer expect over unwrap to document invariant
* rust edition is 2024, mod.rs forbidden

## Tests
* Provider mocks must use responses recorded from real providers.
* Only feature tests allowed
* Every feature test corresponds to one user scenario.
* Name every feature test after its user scenario in snake case, omitting articles. `A user creates a chain` becomes `user_creates_chain`.
