package tests

import (
	"fmt"
	"sync/atomic"
	"testing"

	"go.laravel.com/hash"
	"go.laravel.com/laraveltest"
	"go.laravel.com/model"

	"github.com/luisfelipeluis49/actaz/models"
)

// The four demo profiles (AGENTS.md section 4). Their permissions are the
// committed reference data, so no demo seeding is needed.
const (
	Administrator    = models.ProfileAdministrator
	AutonomousLawyer = models.ProfileAutonomousLawyer
	SupervisedLawyer = models.ProfileSupervisedLawyer
	Collaborator     = models.ProfileCollaborator
)

// Password is the password of every factory user.
const Password = "password"

var sequence atomic.Int64

// Unique returns prefix-<n>, unique in the test binary. Factories use it for
// every unique column (slug, email, profile name) so parallel tests, which run
// in separate transactions, never wait on each other's uncommitted rows.
func Unique(prefix string) string {
	return fmt.Sprintf("%s-%d", prefix, sequence.Add(1))
}

// Firm is a tenant created for a test, with the client that every user and
// request of the test goes through.
type Firm struct {
	T      testing.TB
	Client *laraveltest.Client
	Model  models.Firm
}

// NewFirm builds the application (tests.New) and one firm in it. The firm
// comes with its reference rows (funnel stages, rate bands, tax profile)
// because the database triggers create them.
func NewFirm(t testing.TB, with ...laraveltest.Option) *Firm {
	t.Helper()

	return FirmIn(t, New(t, with...))
}

// TwoFirms returns two firms of one application, for cross-tenant (IDOR)
// tests: whatever the first firm's users create, the second firm's users must
// not see.
func TwoFirms(t testing.TB, with ...laraveltest.Option) (*Firm, *Firm) {
	t.Helper()

	first := NewFirm(t, with...)

	return first, first.Another()
}

// Another creates one more firm in the same application.
func (f *Firm) Another() *Firm {
	f.T.Helper()

	return FirmIn(f.T, f.Client)
}

// FirmIn creates a firm in an application built by NewWithRoutes or New.
func FirmIn(t testing.TB, client *laraveltest.Client) *Firm {
	t.Helper()

	slug := Unique("escritorio")
	row := models.Firm{Name: "Escritório " + slug, Slug: slug}
	Insert(t, client, &row)

	return &Firm{T: t, Client: client, Model: row}
}

// Insert creates a row with the application's model layer and fails the test
// on error. Module factories (tests/factories_<module>.go) are built on it.
func Insert[T any](t testing.TB, client *laraveltest.Client, row *T) *T {
	t.Helper()

	if err := model.Create(client.Context(), row); err != nil {
		t.Fatalf("creating %T: %v", *row, err)
	}

	return row
}

// Member is a user with a membership in a firm.
type Member struct {
	Firm        *Firm
	User        models.User
	Membership  models.FirmUser
	Profile     models.Profile
	Permissions []string
}

// User creates a user whose membership has the named profile
// (tests.Administrator, tests.AutonomousLawyer, ...). The password is Password.
func (f *Firm) User(profile string) *Member {
	f.T.Helper()

	row := loadProfile(f.T, f.Client, profile)

	return f.memberOf(row)
}

// Admin, Lawyer, Supervised and Staff are the four demo profiles.
func (f *Firm) Admin() *Member      { return f.User(Administrator) }
func (f *Firm) Lawyer() *Member     { return f.User(AutonomousLawyer) }
func (f *Firm) Supervised() *Member { return f.User(SupervisedLawyer) }
func (f *Firm) Staff() *Member      { return f.User(Collaborator) }

// UserWith creates a user whose profile holds exactly the given permission
// keys. Profiles are global, so each call adds a throwaway profile (rolled
// back with the test) and a membership that resolves it exactly as production
// does. An unknown key fails the test: a typo never passes as "no permission".
func (f *Firm) UserWith(keys ...string) *Member {
	f.T.Helper()

	return f.memberOf(newProfile(f.T, f.Client, keys))
}

func (f *Firm) memberOf(profile models.Profile) *Member {
	f.T.Helper()

	user := newUser(f.T, f.Client)
	member := models.FirmUser{FirmID: f.Model.ID, UserID: user.ID, ProfileID: profile.ID}

	if profile.Name == SupervisedLawyer {
		kind := "estagiario"
		member.SupervisionKind = &kind
	}

	Insert(f.T, f.Client, &member)

	return &Member{
		Firm: f, User: user, Membership: member, Profile: profile, Permissions: keysOf(f.T, f.Client, profile.ID),
	}
}

func newUser(t testing.TB, client *laraveltest.Client) models.User {
	t.Helper()

	hashed, err := hash.Make(client.Context(), Password)
	if err != nil {
		t.Fatal(err)
	}

	name := Unique("usuario")
	user := models.User{Name: name, Email: name + "@exemplo.test", Password: hashed}

	return *Insert(t, client, &user)
}

func itoa(n int64) string { return fmt.Sprint(n) }
