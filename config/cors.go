package config

import "go.laravel.com/middleware"

// Cors returns the CORS policy of src/config/cors.rs: any origin, method and
// header may call api/*, without credentials.
//
// The Rust max_age of zero seconds cannot be written here: a zero MaxAge means
// "the browser's default", so preflight caching is left to the browser.
func Cors() middleware.HandleCORS {
	return middleware.HandleCORS{Paths: []string{"api/*"}}
}
