package models

import "time"

// Permission is one capability key such as "adm.users.manage".
type Permission struct {
	ID          int64     `json:"id"`
	Key         string    `json:"key" db:"key"`
	Area        string    `json:"area"`
	Description string    `json:"description"`
	CreatedAt   time.Time `json:"created_at"`
	UpdatedAt   time.Time `json:"updated_at"`
}
