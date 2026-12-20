# ADR 0007: Closed roles may re-register; dual roles are allowed

## Re-registration after close

An admin can close a registry role. The same address may then register again for
that role with a fresh profile hash. The new record starts unverified; reputation
is stored by the separate reputation contract and is intentionally not reset.

## Idempotency rule

Calling `register` for a role that is already `Registered`, `Verified`, or
`Suspended` is rejected with `AlreadyRegistered` (error 200). Re-registration is
only allowed when the existing record has status `Closed`.

## Dual roles

A single address may hold more than one role (e.g. `Trader` and `Supplier`)
simultaneously. Each role is stored as an independent record keyed by
`(address, role)`. Registering a second role does not conflict with, nor affect,
any other role record for the same address. There is no concept of a "conflicting
role" at the registry level; access control in `group_buy` and `disputes` enforces
any role-specific restrictions at call time.
