// Package zone owns the firm's time zone. Storage is UTC; every date and time
// a person reads is São Paulo local time (AGENTS.md section 1).
package zone

import (
	"time"
	_ "time/tzdata" // the zone loads on hosts without zoneinfo (CI images, containers)
)

// Name is the IANA name of the firm's zone.
const Name = "America/Sao_Paulo"

// Location is the zone, loaded once when the program starts. The package
// panics at start-up when the zone data is missing (time/tzdata is linked in, so
// this means a broken build), so no request ever runs
// with a silently wrong zone.
var Location = mustLoad(Name)

func mustLoad(name string) *time.Location {
	loc, err := time.LoadLocation(name)
	if err != nil {
		panic("zone: cannot load " + name + ": " + err.Error())
	}

	return loc
}
