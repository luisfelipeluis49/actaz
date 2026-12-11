// Package resources embeds the server-side views into the binary.
package resources

import (
	"embed"
	"io/fs"
)

//go:embed go-views
var files embed.FS

// Views holds the Go-template views. They live in go-views until the cutover,
// because resources/views/app.html uses the Rust template syntax.
var Views, _ = fs.Sub(files, "go-views")
