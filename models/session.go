package models

import "time"

// Session is a row of the sessions table the framework's database driver
// keeps. The payload is encrypted session data and never serialized.
type Session struct {
	ID           string    `json:"id"`
	UserID       *int64    `json:"user_id"`
	IPAddress    *string   `json:"ip_address" db:"ip_address"`
	UserAgent    *string   `json:"user_agent"`
	Payload      string    `json:"-"`
	LastActivity time.Time `json:"last_activity"`
}
