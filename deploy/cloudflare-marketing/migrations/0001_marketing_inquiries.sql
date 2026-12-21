-- Demo requests from the actaz.com.br contact form (#383).
-- Mirrors the app's marketing_inquiries table; D1 encrypts data at rest.
CREATE TABLE marketing_inquiries (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    name TEXT NOT NULL,
    email TEXT NOT NULL,
    phone TEXT,
    message TEXT NOT NULL,
    firm_name TEXT,
    team_size TEXT,
    consent_text_version TEXT NOT NULL,
    consented_at INTEGER NOT NULL,
    created_at INTEGER NOT NULL
);
