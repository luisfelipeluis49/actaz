package tests

import "testing"

var refusedURLs = []string{
	"postgres://luis@localhost/actaz", "postgres://luis@localhost/actaz/", "postgres://luis@localhost/ACTAZ?host=/var/run/postgresql",
	"postgres://luis@localhost/x?dbname=actaz", "host=h dbname=actaz user=u", "host=h dbname=actaz",
	"postgres://u@h/actaz#frag", "postgres://u@h/other/actaz", "postgres://u@h/?dbname=actaz", "postgres://u@h/actaz//",
}

var allowedURLs = []string{
	"postgres://luis@localhost/actaz_wt_f5?host=/var/run/postgresql", "postgres://luis@localhost/actaz_test", "",
	"host=h dbname=actaz_go_1", "postgres://u@h/myactaz",
}

func TestTheActazDatabaseIsRefusedAsTheShellGuardDoes(t *testing.T) {
	for _, url := range refusedURLs {
		if !namesActaz(url) {
			t.Errorf("%q must be refused", url)
		}
	}

	for _, url := range allowedURLs {
		if namesActaz(url) {
			t.Errorf("%q must be allowed", url)
		}
	}
}
