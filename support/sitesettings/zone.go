package sitesettings

import "time"

// sao is the zone every user-facing date of the firm is counted in.
func sao() *time.Location {
	zone, err := time.LoadLocation("America/Sao_Paulo")
	if err != nil {
		return time.UTC
	}

	return zone
}
