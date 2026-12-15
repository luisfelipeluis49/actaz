package crmreports

import (
	"cmp"
	"context"
	"slices"

	"go.laravel.com/date"
	"go.laravel.com/db"

	"github.com/luisfelipeluis49/actaz/models"
)

// Counts holds created/won/lost/open counts for one bucket.
type Counts struct {
	Created int64 `json:"created"`
	Won     int64 `json:"won"`
	Lost    int64 `json:"lost"`
	Open    int64 `json:"open"`
}

// Totals is the overall summary row.
type Totals struct {
	Created      int64  `json:"created"`
	Won          int64  `json:"won"`
	Lost         int64  `json:"lost"`
	Open         int64  `json:"open"`
	ConversionBp *int64 `json:"conversion_bp"`
}

// MonthRow is one month bucket in the report.
type MonthRow struct {
	Month   string `json:"month"`
	Created int64  `json:"created"`
	Won     int64  `json:"won"`
	Lost    int64  `json:"lost"`
}

// AreaRow is one practice-area bucket in the report.
type AreaRow struct {
	Area         string `json:"area"`
	Created      int64  `json:"created"`
	Won          int64  `json:"won"`
	Lost         int64  `json:"lost"`
	ConversionBp *int64 `json:"conversion_bp"`
}

// LossReasonRow is one loss-reason count in the report.
type LossReasonRow struct {
	LossReason string `json:"loss_reason"`
	Count      int64  `json:"count"`
}

// LawyerRow is one responsible-lawyer (or unassigned/removed) row.
type LawyerRow struct {
	Kind         string  `json:"kind"`
	Name         *string `json:"name"`
	Won          int64   `json:"won"`
	Lost         int64   `json:"lost"`
	ConversionBp *int64  `json:"conversion_bp"`
}

// ChannelRow is one capture-channel bucket.
type ChannelRow struct {
	Channel      *string `json:"channel"`
	Created      int64   `json:"created"`
	Won          int64   `json:"won"`
	Lost         int64   `json:"lost"`
	ConversionBp *int64  `json:"conversion_bp"`
}

// Summary is the full CRM conversion report payload.
type Summary struct {
	Totals       Totals          `json:"totals"`
	ByMonth      []MonthRow      `json:"by_month"`
	ByArea       []AreaRow       `json:"by_area"`
	ByLossReason []LossReasonRow `json:"by_loss_reason"`
	ByLawyer     []LawyerRow     `json:"by_lawyer"`
	ByChannel    []ChannelRow    `json:"by_channel"`
}

type reportRow struct {
	PeriodMonth          date.Date `db:"period_month"`
	PracticeArea         string    `db:"practice_area"`
	SourceChannel        *string   `db:"source_channel"`
	Status               string    `db:"status"`
	LossReason           *string   `db:"loss_reason"`
	AssigneeMembershipID *int64    `db:"assignee_membership_id"`
	Count                int64     `db:"count"`
}

type memberRow struct {
	ID   int64  `db:"id"`
	Name string `db:"name"`
}

const summarySQL = `SELECT period_month, practice_area, source_channel, status, loss_reason, assignee_membership_id,
		sum(n)::bigint AS count
	FROM (
		SELECT (date_trunc('month', o.created_at AT TIME ZONE 'America/Sao_Paulo'))::date AS period_month,
		       o.practice_area, c.source AS source_channel, o.status, o.loss_reason,
		       o.responsible_member_id AS assignee_membership_id, count(*)::bigint AS n
		FROM opportunities o JOIN contacts c ON c.firm_id = o.firm_id AND c.id = o.contact_id
		WHERE o.firm_id = ?
		  AND o.created_at >= (?::date::timestamp AT TIME ZONE 'America/Sao_Paulo')
		  AND o.created_at < ((?::date + INTERVAL '1 month')::timestamp AT TIME ZONE 'America/Sao_Paulo')
		GROUP BY 1, 2, 3, 4, 5, 6
		UNION ALL
		SELECT period_month, practice_area, source_channel, outcome, loss_reason, assignee_membership_id, count
		FROM crm_funnel_aggregates
		WHERE firm_id = ?
	) AS rows
	WHERE period_month BETWEEN ? AND ?
	  AND (?::text IS NULL OR practice_area = ?)
	  AND (?::text IS NULL OR source_channel = ?)
	GROUP BY period_month, practice_area, source_channel, status, loss_reason, assignee_membership_id`

// SummaryFor queries live opportunities and retained aggregates for firmID.
func SummaryFor(ctx context.Context, firmID int64, f Filters) (Summary, error) {
	rows, err := db.Select[reportRow](ctx, summarySQL,
		firmID, f.From, f.To, firmID, f.From, f.To, f.Area, f.Area, f.Channel, f.Channel)
	if err != nil {
		return Summary{}, err
	}
	members, err := db.Select[memberRow](ctx,
		"SELECT fu.id, u.name FROM firm_user fu JOIN users u ON u.id = fu.user_id WHERE fu.firm_id = ?", firmID)
	if err != nil {
		return Summary{}, err
	}

	return fold(f, rows, members), nil
}

type accumulator struct {
	months      []date.Date
	total       Counts
	byMonth     []Counts
	byArea      []Counts
	byReason    []int64
	byLawyer    map[int64]Counts
	unassigned  Counts
	hasUnassign bool
	removed     Counts
	hasRemoved  bool
	byChannel   map[string]Counts
	nilChannel  Counts
	hasNilChan  bool
}

func fold(f Filters, rows []reportRow, members []memberRow) Summary {
	months := monthRange(f.From, f.To)
	acc := accumulator{
		months:    months,
		byMonth:   make([]Counts, len(months)),
		byArea:    make([]Counts, len(models.PracticeAreas)),
		byReason:  make([]int64, len(models.LossReasons)),
		byLawyer:  map[int64]Counts{},
		byChannel: map[string]Counts{},
	}
	memberNames := make(map[int64]string, len(members))
	for _, m := range members {
		memberNames[m.ID] = m.Name
	}
	for _, r := range rows {
		acc.addRow(r, memberNames)
	}

	return acc.build(memberNames)
}

func (a *accumulator) addRow(r reportRow, memberNames map[int64]string) {
	c := rowCounts(r)
	addCounts(&a.total, c)
	if idx := slices.Index(a.months, r.PeriodMonth); idx >= 0 {
		addCounts(&a.byMonth[idx], c)
	}
	if idx := slices.Index(models.PracticeAreas, r.PracticeArea); idx >= 0 {
		addCounts(&a.byArea[idx], c)
	}
	if c.Lost > 0 && r.LossReason != nil {
		if idx := slices.Index(models.LossReasons, *r.LossReason); idx >= 0 {
			a.byReason[idx] += r.Count
		}
	}
	a.addLawyer(r.AssigneeMembershipID, c, memberNames)
	a.addChannel(r.SourceChannel, c)
}

func (a *accumulator) addLawyer(id *int64, c Counts, memberNames map[int64]string) {
	if id == nil {
		addCounts(&a.unassigned, c)
		a.hasUnassign = true
		return
	}
	if _, ok := memberNames[*id]; !ok {
		addCounts(&a.removed, c)
		a.hasRemoved = true
		return
	}
	cur := a.byLawyer[*id]
	addCounts(&cur, c)
	a.byLawyer[*id] = cur
}

func (a *accumulator) addChannel(ch *string, c Counts) {
	if ch == nil {
		addCounts(&a.nilChannel, c)
		a.hasNilChan = true
		return
	}
	cur := a.byChannel[*ch]
	addCounts(&cur, c)
	a.byChannel[*ch] = cur
}

func (a *accumulator) build(memberNames map[int64]string) Summary {
	return Summary{
		Totals:       Totals{Created: a.total.Created, Won: a.total.Won, Lost: a.total.Lost, Open: a.total.Open, ConversionBp: ConversionBp(a.total.Won, a.total.Lost)},
		ByMonth:      a.monthRows(),
		ByArea:       a.areaRows(),
		ByLossReason: a.lossRows(),
		ByLawyer:     a.lawyerRows(memberNames),
		ByChannel:    a.channelRows(),
	}
}

func (a *accumulator) monthRows() []MonthRow {
	out := make([]MonthRow, 0, len(a.months))
	for i, m := range a.months {
		c := a.byMonth[i]
		out = append(out, MonthRow{Month: monthLabel(m), Created: c.Created, Won: c.Won, Lost: c.Lost})
	}

	return out
}

func (a *accumulator) areaRows() []AreaRow {
	out := []AreaRow{}
	for i, area := range models.PracticeAreas {
		c := a.byArea[i]
		if c.Created > 0 {
			out = append(out, AreaRow{Area: area, Created: c.Created, Won: c.Won, Lost: c.Lost, ConversionBp: ConversionBp(c.Won, c.Lost)})
		}
	}

	return out
}

func (a *accumulator) lossRows() []LossReasonRow {
	out := []LossReasonRow{}
	for i, reason := range models.LossReasons {
		if a.byReason[i] > 0 {
			out = append(out, LossReasonRow{LossReason: reason, Count: a.byReason[i]})
		}
	}

	return out
}

func (a *accumulator) lawyerRows(memberNames map[int64]string) []LawyerRow {
	out := []LawyerRow{}
	for id, c := range a.byLawyer {
		name := memberNames[id]
		out = append(out, LawyerRow{Kind: "member", Name: &name, Won: c.Won, Lost: c.Lost, ConversionBp: ConversionBp(c.Won, c.Lost)})
	}
	slices.SortFunc(out, func(x, y LawyerRow) int { return cmp.Compare(*x.Name, *y.Name) })
	if a.hasRemoved {
		out = append(out, LawyerRow{Kind: "removed", Won: a.removed.Won, Lost: a.removed.Lost, ConversionBp: ConversionBp(a.removed.Won, a.removed.Lost)})
	}
	if a.hasUnassign {
		out = append(out, LawyerRow{Kind: "unassigned", Won: a.unassigned.Won, Lost: a.unassigned.Lost, ConversionBp: ConversionBp(a.unassigned.Won, a.unassigned.Lost)})
	}

	return out
}

func (a *accumulator) channelRows() []ChannelRow {
	out := []ChannelRow{}
	for _, ch := range Channels {
		if c, ok := a.byChannel[ch]; ok {
			name := ch
			out = append(out, ChannelRow{Channel: &name, Created: c.Created, Won: c.Won, Lost: c.Lost, ConversionBp: ConversionBp(c.Won, c.Lost)})
		}
	}
	if a.hasNilChan {
		c := a.nilChannel
		out = append(out, ChannelRow{Channel: nil, Created: c.Created, Won: c.Won, Lost: c.Lost, ConversionBp: ConversionBp(c.Won, c.Lost)})
	}

	return out
}

func rowCounts(r reportRow) Counts {
	c := Counts{Created: r.Count}
	switch r.Status {
	case "won":
		c.Won = r.Count
	case "lost":
		c.Lost = r.Count
	case "open":
		c.Open = r.Count
	}

	return c
}

func addCounts(dst *Counts, src Counts) {
	dst.Created += src.Created
	dst.Won += src.Won
	dst.Lost += src.Lost
	dst.Open += src.Open
}
