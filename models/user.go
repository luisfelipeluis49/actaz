package models

import (
	"context"
	"strconv"
	"time"

	"go.laravel.com/auth"
	"go.laravel.com/model"
)

// User is a person who can sign in. The password hash and the remember token
// never leave the server: json:"-" keeps them out of every response and page.
type User struct {
	ID              int64      `json:"id"`
	Name            string     `json:"name"`
	Email           string     `json:"email"`
	EmailVerifiedAt *time.Time `json:"email_verified_at"`
	Password        string     `json:"-"`
	RememberToken   *string    `json:"-"`
	CreatedAt       time.Time  `json:"created_at"`
	UpdatedAt       time.Time  `json:"updated_at"`
	DeletedAt       *time.Time `json:"deleted_at"`
}

// AuthIdentifier is the user's ID as the session stores it.
func (u User) AuthIdentifier() string {
	return strconv.FormatInt(u.ID, 10)
}

// AuthPassword is the stored bcrypt hash.
func (u User) AuthPassword() string {
	return u.Password
}

// AuthRememberToken is the remember token, or "" when there is none.
func (u User) AuthRememberToken() string {
	if u.RememberToken == nil {
		return ""
	}

	return *u.RememberToken
}

// CurrentUser returns the signed-in user, or nil for a guest.
func CurrentUser(ctx context.Context) *User {
	return auth.User[User](ctx)
}

// Users finds users for the session middleware. A removed user stays out of
// Find, so an open session ends on its next request, while FindForLogin still
// returns them so the login form can say why they cannot sign in.
type Users struct {
	auth.ModelUsers[User]
}

// Find loads the user a session names, unless the user was removed.
func (Users) Find(ctx context.Context, id string) (*User, error) {
	user, err := model.Query[User]().WhereNull("deleted_at").Find(ctx, id)

	return auth.Found(&user, err)
}
