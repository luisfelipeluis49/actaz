package sitetheme

import "time"

func loadZone() (*time.Location, error) { return time.LoadLocation("America/Sao_Paulo") }
