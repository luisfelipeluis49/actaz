package jurimetrics

import (
	"cmp"
	"fmt"
	"slices"
	"strings"
)

// Dimensions of the history, in display order.
var Dimensions = []string{"area", "tribunal", "fase", "responsavel", "cliente", "periodo"}

// Lookup names the groups that are not self-describing: members by user id and
// practice areas by slug. A missing area title falls back to the slug.
type Lookup struct {
	Members   map[int64]string
	AreaTitle func(slug string) string
}

// notInformed sorts after every real key ("~" is above letters and digits).
const (
	lastKey     = "~"
	notInformed = "Não informado"
)

var phaseLabels = map[string]string{
	"knowledge": "Conhecimento", "appeal": "Recursal", "enforcement": "Execução", "closed": "Encerrada",
}

// Group is one row of a dimension table.
type Group struct {
	Key   string `json:"key"`
	Label string `json:"label"`
	Summary
}

func (l Lookup) areaLabel(slug string) string {
	if l.AreaTitle != nil {
		if title := l.AreaTitle(slug); title != "" {
			return title
		}
	}

	return slug
}

// groupOf is the group a fact falls in for one dimension, as (sort key, label).
func (l Lookup) groupOf(f Fact, dimension string) (string, string) {
	switch dimension {
	case "area":
		return orNone(f.Area, l.areaLabel)
	case "tribunal":
		return courtGroup(f)
	case "fase":
		return orNone(f.Phase, phaseLabel)
	case "responsavel":
		return l.memberGroup(f)
	case "cliente":
		return clientGroup(f)
	default:
		return f.OutcomeAt.Format("2006-01"), f.OutcomeAt.Format("01/2006")
	}
}

func orNone(value *string, label func(string) string) (string, string) {
	if value == nil {
		return lastKey, notInformed
	}

	return *value, label(*value)
}

func phaseLabel(phase string) string {
	if label, ok := phaseLabels[phase]; ok {
		return label
	}

	return "Outra"
}

func courtGroup(f Fact) (string, string) {
	var parts []string
	for _, part := range []*string{f.Court, f.District} {
		if part != nil && strings.TrimSpace(*part) != "" {
			parts = append(parts, strings.TrimSpace(*part))
		}
	}
	if len(parts) == 0 {
		return lastKey, notInformed
	}
	label := strings.Join(parts, " · ")

	return label, label
}

func (l Lookup) memberGroup(f Fact) (string, string) {
	if f.Responsible == nil {
		return lastKey, "Sem responsável"
	}
	name, ok := l.Members[*f.Responsible]
	if !ok {
		name = "Ex-membro"
	}

	return fmt.Sprintf("%020d", *f.Responsible), name
}

func clientGroup(f Fact) (string, string) {
	switch {
	case f.ClientKind == nil:
		return lastKey, notInformed
	case *f.ClientKind == "pf":
		return "pf", "Pessoa física"
	default:
		return "pj", "Pessoa jurídica"
	}
}

// Aggregate groups facts by dimension, drops every group with fewer than
// MinCell cases, and orders the rest by size (largest first), then label; the
// period dimension is ordered by month. No placeholder row marks a dropped
// group, so the table does not reveal how many small groups there were.
func (l Lookup) Aggregate(facts []Fact, dimension string) []Group {
	groups := []Group{}
	for key, b := range l.buckets(facts, dimension) {
		if int64(len(b.members)) >= MinCell {
			groups = append(groups, Group{Key: key, Label: b.label, Summary: Summarize(b.members)})
		}
	}
	sortGroups(groups, dimension)

	return groups
}

type bucket struct {
	label   string
	members []*Fact
}

// buckets sorts the facts into their groups by sort key.
func (l Lookup) buckets(facts []Fact, dimension string) map[string]*bucket {
	buckets := map[string]*bucket{}
	for i := range facts {
		key, label := l.groupOf(facts[i], dimension)
		if buckets[key] == nil {
			buckets[key] = &bucket{label: label}
		}
		buckets[key].members = append(buckets[key].members, &facts[i])
	}

	return buckets
}

func sortGroups(groups []Group, dimension string) {
	if dimension == "periodo" {
		slices.SortFunc(groups, func(a, b Group) int { return cmp.Compare(a.Key, b.Key) })

		return
	}
	slices.SortFunc(groups, func(a, b Group) int {
		return cmp.Or(cmp.Compare(b.N, a.N), cmp.Compare(a.Label, b.Label))
	})
}

// OutcomeCount is how many cases ended in one outcome.
type OutcomeCount struct {
	Outcome string `json:"outcome"`
	N       int64  `json:"n"`
}

// Distribution is how many cases ended in each outcome, small cells dropped,
// in Outcomes order.
func Distribution(facts []Fact) []OutcomeCount {
	rows := []OutcomeCount{}
	for _, outcome := range Outcomes {
		n := int64(0)
		for _, f := range facts {
			if f.Outcome == outcome {
				n++
			}
		}
		if n >= MinCell {
			rows = append(rows, OutcomeCount{outcome, n})
		}
	}

	return rows
}

// DimensionTable is the groups of one dimension.
type DimensionTable struct {
	Key    string  `json:"key"`
	Groups []Group `json:"groups"`
}

// Overview is the whole picture for a set of facts. With fewer than MinCell
// cases overall nothing is reported at all.
type Overview struct {
	Total        *Summary         `json:"total"`
	Distribution []OutcomeCount   `json:"distribution"`
	Dimensions   []DimensionTable `json:"dimensions"`
}

// Overview builds the picture.
func (l Lookup) Overview(facts []Fact) Overview {
	tables := make([]DimensionTable, 0, len(Dimensions))
	if int64(len(facts)) < MinCell {
		for _, key := range Dimensions {
			tables = append(tables, DimensionTable{key, []Group{}})
		}

		return Overview{Distribution: []OutcomeCount{}, Dimensions: tables}
	}
	all := make([]*Fact, len(facts))
	for i := range facts {
		all[i] = &facts[i]
	}
	total := Summarize(all)
	for _, key := range Dimensions {
		tables = append(tables, DimensionTable{key, l.Aggregate(facts, key)})
	}

	return Overview{Total: &total, Distribution: Distribution(facts), Dimensions: tables}
}
