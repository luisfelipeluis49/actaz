# Go test harness

The harness lives in `tests/` (package `tests`, issue #258 task F5). It lets a module port its Rust tests one for one with almost no setup code, and it makes the security invariants (AGENTS.md section 5) the cheapest thing to assert. Framework reference: `.agents/skills/testing-laravel-go-apps/SKILL.md` and `<docs>/testing.md`.

| File | What it holds |
| --- | --- |
| `tests/tests.go` | `tests.New`, `tests.NewWithRoutes`: the application with a refreshed database |
| `tests/db.go` | the `DATABASE_URL` check |
| `tests/factories.go`, `factories_access.go` | `NewFirm`, `TwoFirms`, `firm.User(profile)`, `UserWith`, `Insert` |
| `tests/auth.go` | `ActingAs`, `WithPermissions`, `Guest`, `JSON`, `Visit` |
| `tests/assert.go` | the contract assertions |
| `tests/matrix.go` | `RunSecurityMatrix` |
| `tests/netguard.go` | the network guard |
| `tests/clock.go` | the frozen clock in São Paulo |
| `tests/factories_<module>.go` | where each module adds its own factories |

## Rules for a test file

- One file per module: `tests/feature/<module>_test.go`, package `feature_test`. The module is the **module** column of [test-map.md](contract/test-map.md) in lower case with `_` for `-` (`law_deadlines_test.go`, `adm_finance_test.go`).
- One function per Rust test, named `Test<Behavior>` in English words that read as a sentence (`TestAnotherFirmsContactAnswersLikeAMissingOne`), taken from the Rust name. Write the Go function name into the **Go target** column of test-map.md in the same PR, as `tests/feature/<module>_test.go::Test<Behavior>`.
- Code that only computes (the `domain` kind: engines, parsers, money) does not need the application: test it in a plain `_test.go` beside the code, as Go tests usually are, and use `tests.At` / `tests.FreezeAt` only when it needs the clock.
- New Go code obeys the Stylus limits (functions of at most 20 lines, files of at most 500).

## Porting a Rust test

| Rust test kind (test-map) | Go |
| --- | --- |
| `RBAC 403` | a row in `RunSecurityMatrix`, or `tests.AssertForbidden(t, member.Client().Get(...))` |
| `IDOR` | `mine, theirs := tests.TwoFirms(t)` then `tests.AssertNotFound(t, foreign, missing)` |
| `422` | `tests.AssertValidation422(t, res, "field")` |
| `contract` | `tests.AssertInertia`, `tests.AssertNoLeak`, `tests.AssertEmptyArrayNotNull` |
| `domain` | a plain Go test; no application |

1. Setup: `firm := tests.NewFirm(t)` replaces the Rust app, refreshed database and demo seeding. A user is `firm.Admin()`, `firm.Lawyer()`, `firm.Supervised()`, `firm.Staff()` or `firm.UserWith("crm.contacts.view")`.
2. Act: `member.Client().Get("/erp/...")`. A test that needs a guest uses `firm.Guest()`.
3. Assert with the helpers below, then `client.AssertDatabaseHas(...)` for the persisted state.
4. Put `t.Parallel()` first unless the test is in the serial list below.

Module rows are created by a factory in `tests/factories_<module>.go`; see Extending the factories.

## Database isolation

`laraveltest.RefreshDatabase` already does the heavy lifting; the harness adds to it, and does not reimplement it:

- Each test binary claims one copy of the database (`<db>_test_<n>`), migrated once and rebuilt only when the test binary changes. Different packages hold different copies, so packages run in parallel.
- Every test runs in one transaction that rolls back. The copy also holds, committed once, the **reference data** that every module needs and nothing environment dependent: the four profiles, the 58 permissions and the 119 grants (`tests.New` passes `SeedOnce("access-control")`). So `firm.User(tests.Collaborator)` has its real permissions without seeding the demo.
- Tests that need the demo firm and users call `client.Seed()`. That commits nothing and costs about 0.17 s, so prefer factories.
- A missing `DATABASE_URL` fails the test with a message that says what to export. The URL is never printed. The tests only ever write to the `<db>_test_<n>` copies; `make check-go` refuses a local `DATABASE_URL` that names `actaz` (CI's service database has that name, so the harness itself does not).

Rules for parallel tests (`t.Parallel()` at the top of the test):

- Create rows only through the factories, which use `tests.Unique` for every unique column (slug, e-mail, profile name). Two parallel transactions that insert the same unique key block each other.
- **Stay serial** (no `t.Parallel()`) when the test calls `client.Seed()` (the demo slug and e-mails collide), commits rows (`team_concurrency_test.go`), or asserts a table-wide row count.
- One `tests.New` per test: a second one waits on the first one's transaction. `TwoFirms`, `Guest()` and every acting client come from one application.
- Postgres `max_connections` bounds the parallel tests. If a machine hits it, run with `go test -parallel 4`.

### Timing

`go test -race -count=1`, same machine and Postgres, before F5 (`origin/main`) and after. The `tests/feature` package, run alone, median of 3 warm runs:

| | before | after |
| --- | --- | --- |
| first run after a code change (rebuilds the database copy) | 30.9 s | 18.9 s |
| warm | 13.2 s | 10.0 s |

The whole `go test -race -count=1 ./...`, base and after interleaved three times on a busy machine (other worktrees were running): base 31.5, 31.1 and 25.9 s, after 32.4, 26.9 and 31.6 s. **The total did not improve**: the critical path is `database/migrations` (25 to 31 s in both), which F5 does not touch and which runs next to the feature package for the whole time. In the same runs the feature package took 22.4, 21.8 and 19.8 s before and 19.0, 18.7 and 19.1 s after, with more tests (the security matrix adds four, and the harness has a package of its own). The harness did not make the whole suite slower, but the whole suite will not get faster until the migrations package does.

What remains in the feature package is one test that verifies two cost-12 bcrypt hashes of the Rust app (5.3 s under `-race`, in parallel with the rest) and the tests that seed the whole demo (0.17 s each).

## Factories

```go
firm := tests.NewFirm(t)                 // an application and one firm
admin := firm.Admin()                    // Member{User, Membership, Profile, Permissions}
agent := firm.UserWith("agenda.view")    // a profile that holds exactly these keys
```

`UserWith` creates a throwaway profile with the given keys, so authorization resolves it exactly as in production (profile, grants, `tenancy.PermissionKeys`). An unknown key fails the test, so a typo cannot pass as "no permission". The four profiles are `tests.Administrator`, `AutonomousLawyer`, `SupervisedLawyer`, `Collaborator`; a supervised lawyer gets `supervision_kind = 'estagiario'` as the schema requires. Every factory user has the password `tests.Password`.

### Extending the factories

A module adds `tests/factories_<module>.go` in package `tests` and hangs its factories on `*Firm`, built on `tests.Insert` (it fails the test on error) and `tests.Unique` (a unique value for each unique column):

```go
// tests/factories_crm.go
package tests

func (f *Firm) Contact(change ...func(*models.Contact)) models.Contact {
	f.T.Helper()

	row := models.Contact{FirmID: f.Model.ID, Name: Unique("Contato"), Type: "lead"}
	for _, apply := range change {
		apply(&row)
	}

	return *Insert(f.T, f.Client, &row)
}
```

## Authentication

```go
member := firm.Staff()
member.Client().Get("/erp").AssertOK()              // ActingAs: the member's session and firm
firm.WithPermissions("crm.contacts.view").Get(...)  // a new member with exactly this key
firm.Guest().Get("/erp")                            // a new browser with no session
tests.JSON(client).GetJSON("/api/x")                // asks for JSON: errors are status codes
tests.Visit(client).Get("/erp")                      // sends an Inertia visit (X-Inertia)
```

Every acting client comes from the firm (`member.Client()`, `firm.ActingAs(m)`), and each one sets the member and the member's firm for its requests. Acting as a member of one firm and then of another through one application works, so an IDOR test may alternate (`TestActingAsSwitchesBetweenFirmsOfOneApplication`). The framework shares one cookie jar between clients made with `ActingAs`, `WithHeader` or `WithSession`, so a login through one is seen by the others; `firm.Guest()` is a new browser with a jar of its own.

## Contract assertions

All take the test and the response first (`t`, `res`) and return the response.

```go
tests.AssertInertia(t, res, "Erp/Dashboard", map[string]any{"auth.is_administrator": false}) // component + subset of props (dot paths)
tests.AssertValidation422(t, res, "email")        // both shapes, see below
tests.AssertForbidden(t, res)                     // 403
tests.AssertUnauthenticated(t, res)               // 401 for a JSON request; redirect to /login for a browser or an Inertia visit
tests.AssertNotFound(t, foreign, missing)         // both 404, and byte-identical bodies
tests.AssertNoLeak(t, res, "password", "remember_token", user.Password, "segredo")
tests.AssertEmptyArrayNotNull(t, res, "data.rows", "items")
```

- **`AssertValidation422`** takes the shape from the response. A JSON client gets `422 {message, errors: {field: ["..."]}}` and the helper checks that `errors.field` is an array with at least one message. An Inertia visit gets a redirect back and the page with `props.errors.field` as **one string**; the helper checks that it is a string, not an array ([inertia.md](contract/inertia.md)). Pass the exact message with the framework's `AssertInvalidMessage` or `AssertExactJSON` when the message matters.
- **`AssertNotFound(t, foreign, missing)`** is the uniform 404 rule (AGENTS.md section 10): ask for a record of another firm and for an ID that does not exist, and the two answers must be identical. Use one acting client for both.
- **`AssertUnauthenticated`** picks the shape from the request that was sent: `Accept: application/json` without `X-Inertia` must get 401, anything else must redirect to `/login`. A JSON guest sent to the login page fails, and so does a browser guest that gets a bare 401.
- **`AssertNoLeak`** reads the JSON body or the whole Inertia page object (props, flash and the rest), from an XHR response or a full page, and walks every level. A name fails if it is a key (any case) and also if it is contained in any value, so pass the key names and the secret values themselves: a secret can leak under a renamed key. A body that is not JSON is scanned as text, raw and HTML-unescaped.
- **`AssertEmptyArrayNotNull`** paths are dot paths relative to the JSON body or the Inertia props. A `null` or a missing path fails; `[]` passes. Make the Go side serialize `[]T{}`, never a nil slice.

## Endpoint security matrix

One row per route replaces four hand-written tests:

```go
func TestTheMemberRoutesObeyTheSecurityMatrix(t *testing.T) {
	tests.RunSecurityMatrix(t, []tests.Endpoint{{
		Name:       "suspend a member",
		Method:     http.MethodPost,
		Path:       "/adm/users/{id}/suspender",
		Permission: policies.PermissionManageUsers,
		Create: func(_ testing.TB, firm *tests.Firm) tests.Target {
			member := firm.Staff().Membership

			return tests.Target{ID: member.ID, Body: suspension(member.Revision)}
		},
	}})
}
```

Each row runs, as parallel subtests with an application of their own:

| Case | Asserts |
| --- | --- |
| guest | 401 |
| no permission (a member who holds no key) | 403, or 404 when `NoPermissionStatus` is `http.StatusNotFound` |
| wrong firm (a member with the key, the record in the other firm) | 404, with the same body as an ID that does not exist |
| permission | not 401, 403, 404 or 5xx on the route's own answer (a redirect it sends counts, wherever it lands); give `Allowed` to assert the exact outcome |

`Create` makes the record in the firm it is given and may be nil for a route with no record (the wrong-firm case is skipped). `Routes` registers extra routes in the application of every case and `With` adds `laraveltest` options. Requests are JSON so each refusal is a status code; test the browser redirect separately with `AssertUnauthenticated`. `tests.SecurityCases(row)` lists the checks of a row; `tests/harness_test.go` runs them against a route with no permission check and a route with no firm scope and requires the right cases to fail.

## Network guard

Tests never reach the network (AGENTS.md section 9). Two layers:

- `http.DefaultTransport` is replaced at package init, for code that calls `net/http` directly.
- `tests.New` wraps the application's own HTTP client (`httpclient`, which builds a dialer of its own), through `Options.HTTP`.

A dial to anything but a loopback address, `localhost` or a unix socket is refused before it resolves or connects, and the test **fails when it ends** even if the code under test swallowed the error, with the address in the message. `httptest.NewServer` (127.0.0.1) keeps working. The failure can land on a parallel sibling of the test that dialed. For side effects use the framework fakes (`httpclienttest.New(client)`, `queuetest`, `mailtest`); the guard is the safety net.

Not covered: raw `net.Dial`, SMTP and the AWS SDK transports. Keep the provider keys blank (`tests/tests.go` does).

## Time

```go
client := tests.FreezeAt(t, tests.New(t), "2026-03-10 23:30") // a São Paulo wall-clock time
tests.Today(client)                                              // 2026-03-10 00:00 in São Paulo
tests.InSaoPaulo(client.Now())                                   // the instant as a São Paulo time
tests.At(t, "2026-12-24")                                        // a time to compare with
```

`date.Now` inside the application returns the machine's local zone, whatever zone the frozen instant was given in. Compare instants with `Equal`, or convert with `tests.InSaoPaulo`. The 23:30 example is already the next day in UTC, which is the case the deadline and finance modules must get right. `time/tzdata` is linked in, so CI images without zoneinfo work.

## Tests of the harness

`tests/harness_test.go` and `tests/netguard_test.go` test the harness itself, including that the assertions fail when they should.
