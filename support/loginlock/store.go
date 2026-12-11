package loginlock

import (
	"context"

	"go.laravel.com/db"
)

type lockRow struct {
	Locked bool `db:"locked"`
}

type countRow struct {
	Failures int `db:"failed_attempts"`
}

// Locked reports whether the pair is locked. It first waits briefly when the
// email has many recent failures from other addresses.
func Locked(ctx context.Context, email, ip string) (bool, error) {
	rows, err := db.Select[countRow](ctx, `SELECT failed_attempts FROM login_attempts
		WHERE email_hash = ? AND last_failed_at > now() - interval '15 minutes'`, globalKey(email))
	if err != nil {
		return false, err
	}

	if len(rows) > 0 && rows[0].Failures >= slowdownThreshold {
		sleep(ctx, slowdown)
	}

	locks, err := db.Select[lockRow](ctx, `SELECT true AS locked FROM login_attempts
		WHERE email_hash = ? AND locked_until IS NOT NULL AND locked_until > now() LIMIT 1`, pairKey(email, ip))

	return len(locks) > 0, err
}

// restarted is true when the stored lock already expired, so the count restarts.
const restarted = `login_attempts.locked_until IS NOT NULL AND login_attempts.locked_until <= now()`

// Fail records a failed login and reports whether the pair is now locked.
func Fail(ctx context.Context, email, ip string) (bool, error) {
	row, err := db.SelectOne[lockRow](ctx, `INSERT INTO login_attempts
			(email_hash, failed_attempts, locked_until, last_failed_at, created_at, updated_at)
		VALUES (?, 1, NULL, now(), now(), now())
		ON CONFLICT (email_hash) DO UPDATE SET
			failed_attempts = CASE WHEN `+restarted+` THEN 1 ELSE login_attempts.failed_attempts + 1 END,
			locked_until = CASE
				WHEN login_attempts.locked_until IS NOT NULL AND login_attempts.locked_until > now()
					THEN login_attempts.locked_until
				WHEN (CASE WHEN `+restarted+` THEN 1 ELSE login_attempts.failed_attempts + 1 END) >= `+maxFailures+`
					THEN now() + interval '15 minutes'
				ELSE NULL END,
			last_failed_at = now(), updated_at = now()
		RETURNING (locked_until IS NOT NULL AND locked_until > now()) AS locked`, pairKey(email, ip))
	if err != nil {
		return false, err
	}

	return row.Locked, countGlobal(ctx, email)
}

// maxFailures is MaxFailures as SQL text.
const maxFailures = "5"

// countGlobal bumps the per-email counter, which never sets a lock and restarts
// once its last failure is older than the window.
func countGlobal(ctx context.Context, email string) error {
	_, err := db.Exec(ctx, `INSERT INTO login_attempts
			(email_hash, failed_attempts, locked_until, last_failed_at, created_at, updated_at)
		VALUES (?, 1, NULL, now(), now(), now())
		ON CONFLICT (email_hash) DO UPDATE SET
			failed_attempts = CASE
				WHEN login_attempts.last_failed_at IS NULL
					OR login_attempts.last_failed_at <= now() - interval '15 minutes' THEN 1
				ELSE login_attempts.failed_attempts + 1 END,
			last_failed_at = now(), updated_at = now()`, globalKey(email))

	return err
}

// Clear removes the pair's lock after a successful login. The per-email
// counter ages out on its own.
func Clear(ctx context.Context, email, ip string) error {
	_, err := db.Exec(ctx, `DELETE FROM login_attempts WHERE email_hash = ?`, pairKey(email, ip))

	return err
}
