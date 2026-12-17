package agentrouting

import (
	"context"
	"math"
	"time"

	"go.laravel.com/date"
	"go.laravel.com/db"

	"github.com/luisfelipeluis49/actaz/services/agents"
)

// monthStart is the first instant of the São Paulo calendar month of $1.
const monthStart = `(date_trunc('month', ?::timestamptz AT TIME ZONE 'America/Sao_Paulo') AT TIME ZONE 'America/Sao_Paulo')`

const usageSQL = `SELECT
	(SELECT COALESCE(SUM(COALESCE(total_tokens, 0)), 0) FROM agent_messages WHERE firm_id = ? AND created_at >= ` + monthStart + `)::bigint AS messages,
	(SELECT COALESCE(SUM(total_tokens), 0) FROM ai_usage_events WHERE firm_id = ? AND created_at >= ` + monthStart + `)::bigint AS events`

type usageRow struct {
	Messages int64
	Events   int64
}

// LoadUsage sums the firm's tokens of the current São Paulo month from
// agent_messages and ai_usage_events.
func LoadUsage(ctx context.Context, firmID int64) (MonthlyUsage, error) {
	return LoadUsageAt(ctx, firmID, date.Now(ctx))
}

// LoadUsageAt is LoadUsage for the month containing now.
func LoadUsageAt(ctx context.Context, firmID int64, now time.Time) (MonthlyUsage, error) {
	row, err := db.SelectOne[usageRow](ctx, usageSQL, firmID, now, firmID, now)
	if err != nil {
		return MonthlyUsage{}, err
	}
	total := max(row.Messages, 0)
	if events := max(row.Events, 0); total > math.MaxInt64-events {
		total = math.MaxInt64
	} else {
		total += events
	}

	return MonthlyUsage{TokensUsed: uint64(total)}, nil
}

// RecordUsageEvent stores the token usage of an LLM call made outside the
// agent runtime (transcription, document validation).
func RecordUsageEvent(ctx context.Context, firmID int64, purpose Purpose, tier agents.Tier, model *string, totalTokens uint64) error {
	tokens := int64(min(totalTokens, math.MaxInt64))
	_, err := db.Exec(ctx,
		"INSERT INTO ai_usage_events (firm_id, purpose, tier, model, total_tokens, created_at) VALUES (?, ?, ?, ?, ?, ?)",
		firmID, purpose.String(), TierLabel(tier), model, tokens, date.Now(ctx))

	return err
}
