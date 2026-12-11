package seeders

import (
	"context"
	_ "embed"

	"go.laravel.com/db"
)

// courtCalendarJSON is the statutory court calendar of the Rust seeder
// (TJSP, TRF3, TRT2, STF, STJ; #25, #97, #104), exported from the database the
// Rust seeder filled (docs/migration/contract/seeds.md). It is data, not code:
// never edit it by hand, regenerate it from the oracle.
//
//go:embed court_calendar.json
var courtCalendarJSON string

const seedSource = "seed"

// courtCalendar adds the courts, units, calendar years and global entries that
// are missing. Rows match by natural key and are never updated: courts by
// (segment, tribunal code), units by (court, external code), years by
// (court, year), entries by (import source, key). Revising an entry seeded
// earlier is left to the calendar module (append-only revisions, ADR 0012).
func courtCalendar(ctx context.Context) error {
	for _, statement := range []string{courtsSQL, unitsSQL, parentsSQL, yearsSQL, entriesSQL} {
		if _, err := db.Exec(ctx, statement, courtCalendarJSON); err != nil {
			return err
		}
	}

	return nil
}

const courtsSQL = `INSERT INTO courts (segment, tribunal_code, acronym, name, state, time_zone, created_at, updated_at)
	SELECT segment, tribunal_code, acronym, name, state, time_zone, now(), now()
	FROM jsonb_to_recordset(?::jsonb -> 'courts') AS c(segment int, tribunal_code int, acronym text,
		name text, state text, time_zone text)
	ON CONFLICT (segment, tribunal_code) DO NOTHING`

const unitsSQL = `INSERT INTO court_units (court_id, kind, name, external_code, time_zone, created_at, updated_at)
	SELECT courts.id, u.kind, u.name, u.external_code, u.time_zone, now(), now()
	FROM jsonb_to_recordset(?::jsonb -> 'units') AS u(court text, kind text, name text, external_code text,
		time_zone text)
	JOIN courts ON courts.acronym = u.court
	WHERE NOT EXISTS (SELECT 1 FROM court_units AS have
		WHERE have.court_id = courts.id AND have.external_code = u.external_code)`

// parentsSQL links each unit to its parent, once the parent row exists. It only
// fills a missing link.
const parentsSQL = `UPDATE court_units SET parent_id = parent.id
	FROM jsonb_to_recordset(?::jsonb -> 'units') AS u(court text, parent text, external_code text)
	JOIN courts ON courts.acronym = u.court
	JOIN court_units AS parent ON parent.court_id = courts.id AND parent.external_code = u.parent
	WHERE court_units.court_id = courts.id AND court_units.external_code = u.external_code
		AND court_units.parent_id IS NULL`

const yearsSQL = `INSERT INTO court_calendar_years (court_id, year, legal_basis, created_at, updated_at)
	SELECT courts.id, y.year, y.legal_basis, now(), now()
	FROM jsonb_to_recordset(?::jsonb -> 'years') AS y(court text, year int, legal_basis text)
	JOIN courts ON courts.acronym = y.court
	ON CONFLICT (court_id, year) DO NOTHING`

const entriesSQL = `INSERT INTO calendar_entries (entry_key, revision, is_current, scope, segment, court_id,
		court_unit_id, applies_to, entry_type, starts_on, ends_on, starts_at, ends_at, title, legal_basis,
		source_url, status, change_reason, import_source, import_external_id, outage_daytime_minutes,
		outage_late_night, outage_extension_granted, civil_holiday, created_at, updated_at)
	SELECT gen_random_uuid()::text, 1, true, e.scope, e.segment, courts.id, unit.id, e.applies_to,
		e.entry_type, e.starts_on, e.ends_on, e.starts_at, e.ends_at, e.title, e.legal_basis, e.source_url,
		e.status, e.change_reason, '` + seedSource + `', e.key, e.outage_daytime_minutes,
		e.outage_late_night, e.outage_extension_granted, e.civil_holiday, now(), now()
	FROM jsonb_to_recordset(?::jsonb -> 'entries') AS e(scope text, segment int, court text, unit text,
		applies_to text, entry_type text, starts_on date, ends_on date, starts_at timestamp, ends_at timestamp,
		title text, legal_basis text, source_url text, status text, change_reason text, key text,
		outage_daytime_minutes int, outage_late_night boolean, outage_extension_granted boolean,
		civil_holiday boolean)
	LEFT JOIN courts ON courts.acronym = e.court
	LEFT JOIN court_units AS unit ON unit.court_id = courts.id AND unit.external_code = e.unit
	WHERE NOT EXISTS (SELECT 1 FROM calendar_entries AS have WHERE have.firm_id IS NULL
		AND have.import_source = '` + seedSource + `' AND have.import_external_id = e.key AND have.is_current)`
