package loginlock

import (
	"context"

	"go.laravel.com/db"

	"github.com/luisfelipeluis49/actaz/support/probe"
)

type failureRow struct {
	Failures int `db:"failed_attempts"`
}

type lockedRow struct {
	Locked bool `db:"locked"`
}

// recentFailuresSQL reads the per-email counter, ignoring one older than the window.
const recentFailuresSQL = `SELECT failed_attempts FROM login_attempts
	WHERE email_hash = ? AND last_failed_at > now() - ? * interval '1 second'`

// lockedSQL finds a lock that has not expired yet.
const lockedSQL = `SELECT 1 FROM login_attempts
	WHERE email_hash = ? AND locked_until IS NOT NULL AND locked_until > now()`

// Slowdown waits SlowdownDelay when the email has SlowdownThreshold recent
// failures from any address. It never refuses: a stranger guessing the address
// from elsewhere can only add a delay, not lock the owner out.
func Slowdown(ctx context.Context, email string, sleep Sleeper) error {
	rows, err := db.Select[failureRow](ctx, recentFailuresSQL, globalKey(email), int(Window.Seconds()))
	if err != nil {
		return err
	}

	if len(rows) > 0 && rows[0].Failures >= SlowdownThreshold {
		sleep(ctx, SlowdownDelay)
	}

	return nil
}

// Locked reports whether the (email, IP) pair is locked. It only reads.
func Locked(ctx context.Context, email, ip string) (bool, error) {
	return probe.Exists(ctx, lockedSQL, pairKey(email, ip))
}

// failSQL counts a failure for the pair and returns whether it is now locked.
//
// WHY the upsert is shaped this way: one statement keeps concurrent failures
// from losing a count. An expired lock restarts the count at 1 (the pair gets a
// fresh window), and a lock still running is never shortened or moved: a
// failure during the lock keeps the original locked_until, so retrying cannot
// buy an earlier unlock or extend the owner's wait.
const failSQL = `INSERT INTO login_attempts
		(email_hash, failed_attempts, locked_until, last_failed_at, created_at, updated_at)
	VALUES (?, 1, NULL, now(), now(), now())
	ON CONFLICT (email_hash) DO UPDATE SET
		failed_attempts = CASE WHEN login_attempts.locked_until <= now() THEN 1
			ELSE login_attempts.failed_attempts + 1 END,
		locked_until = CASE
			WHEN login_attempts.locked_until > now() THEN login_attempts.locked_until
			WHEN (CASE WHEN login_attempts.locked_until <= now() THEN 1
				ELSE login_attempts.failed_attempts + 1 END) >= ?
				THEN now() + ? * interval '1 second'
			ELSE NULL END,
		last_failed_at = now(), updated_at = now()
	RETURNING (locked_until IS NOT NULL AND locked_until > now()) AS locked`

// globalSQL counts a failure for the email across all addresses. It never
// locks, and its count restarts once the last failure is a window old.
const globalSQL = `INSERT INTO login_attempts
		(email_hash, failed_attempts, locked_until, last_failed_at, created_at, updated_at)
	VALUES (?, 1, NULL, now(), now(), now())
	ON CONFLICT (email_hash) DO UPDATE SET
		failed_attempts = CASE WHEN login_attempts.last_failed_at IS NULL
			OR login_attempts.last_failed_at <= now() - ? * interval '1 second' THEN 1
			ELSE login_attempts.failed_attempts + 1 END,
		last_failed_at = now(), updated_at = now()`

const clearSQL = `DELETE FROM login_attempts WHERE email_hash = ?`

// Fail records a failed login and reports whether the pair is now locked.
func Fail(ctx context.Context, email, ip string) (bool, error) {
	row, err := db.SelectOne[lockedRow](ctx, failSQL, pairKey(email, ip), MaxFailures, int(Window.Seconds()))
	if err != nil {
		return false, err
	}

	_, err = db.Exec(ctx, globalSQL, globalKey(email), int(Window.Seconds()))

	return row.Locked, err
}

// Clear removes the pair's lock after a successful login. The per-email
// counter ages out on its own.
func Clear(ctx context.Context, email, ip string) error {
	_, err := db.Exec(ctx, clearSQL, pairKey(email, ip))

	return err
}
