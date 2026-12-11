// Package system holds handlers that report on the application itself.
package system

import "go.laravel.com/web"

// Health answers GET /api/health for smoke tests and uptime probes.
func Health(*web.Request) *web.Response {
	return web.JSON(map[string]string{"status": "ok"})
}
