package feature_test

import (
	"net/url"
	"slices"
	"strconv"
	"testing"

	"go.laravel.com/db"
	"go.laravel.com/laraveltest"
	"go.laravel.com/model"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/tests"
)

const rulesPath = "/erp/juridico/processos-parados/regras"

type ruleRow struct {
	ID           int64   `json:"id"`
	PracticeArea *string `json:"practice_area"`
	Days         int32   `json:"days"`
}

func ruleForm(area, days string) url.Values {
	return url.Values{"practice_area": {area}, "days": {days}}
}

func rulePath(id int64) string { return rulesPath + "/" + strconv.FormatInt(id, 10) }

func TestRulesNeedLawStagnationManage(t *testing.T) {
	t.Parallel()

	fx := newStagnationFixture(t)
	firmRule(t, fx.firmA, "", 60)
	manager := fx.firmA.UserWith("law.cases.view", "law.cases.manage")

	tests.AssertForbidden(t, manager.Client().Get(rulesPath))
	tests.AssertForbidden(t, manager.Client().Post(rulesPath, ruleForm("direito-do-trabalho", "30")))
	res := fx.admin.Client().Get(rulesPath).AssertInertia("Erp/Law/Stagnation/Rules")
	rules := res.Prop[[]ruleRow]("rules")
	if len(rules) != 1 || rules[0].PracticeArea != nil || rules[0].Days != 60 {
		t.Errorf("rules %+v", rules)
	}
}

func TestAdminsAddUpdateAndDeleteAreaOverrides(t *testing.T) {
	t.Parallel()

	fx := newStagnationFixture(t)
	firmRule(t, fx.firmA, "", 60)
	admin := fx.admin.Client().WithoutRedirects()
	wantRuleRefusals(admin)
	admin.Post(rulesPath, ruleForm("direito-do-trabalho", "7")).AssertFound()
	rule := storedRule(t, fx, "direito-do-trabalho")
	admin.Put(rulePath(rule.ID), url.Values{"days": {"730"}}).AssertFound()
	if rule.Days != 7 || storedRule(t, fx, "direito-do-trabalho").Days != 730 {
		t.Errorf("days %d then %d", rule.Days, storedRule(t, fx, "direito-do-trabalho").Days)
	}
	admin.Delete(rulePath(rule.ID)).AssertFound()
	wantRuleGone(t, fx, rule.ID)
	wantRuleActions(t, fx, rule.ID)
}

func wantRuleGone(t testing.TB, fx stagnationFixture, id int64) {
	t.Helper()

	if _, err := model.Find[models.StagnationRule](fx.firmA.Client.Context(), id); err == nil {
		t.Error("the rule must be deleted")
	}
}

// wantRuleRefusals checks the pt-BR messages of a refused rule.
func wantRuleRefusals(admin *laraveltest.Client) {
	for days, message := range map[string]string{"6": "Informe no mínimo 7 dias.", "731": "Informe no máximo 730 dias."} {
		admin.Post(rulesPath, ruleForm("direito-do-trabalho", days)).AssertInvalidMessage("days", message)
	}
	admin.Post(rulesPath, ruleForm("direito-espacial", "30")).AssertInvalidMessage("practice_area", "Selecione uma área válida.")
	admin.Post(rulesPath, ruleForm("", "30")).AssertInvalidMessage("practice_area", "Já existe uma regra para esta área. Altere a regra existente.")
}

func storedRule(t testing.TB, fx stagnationFixture, area string) models.StagnationRule {
	t.Helper()

	row, err := model.Query[models.StagnationRule]().WhereEq("firm_id", fx.firmA.Model.ID).WhereEq("practice_area", area).First(fx.firmA.Client.Context())
	if err != nil {
		t.Fatalf("override created: %v", err)
	}

	return row
}

func wantRuleActions(t testing.TB, fx stagnationFixture, id int64) {
	t.Helper()

	actions, err := db.Select[string](fx.firmA.Client.Context(),
		"SELECT action FROM activity_log WHERE subject_type = 'StagnationRule' AND subject_id = ? ORDER BY id", id)
	want := []string{"stagnation_rule.created", "stagnation_rule.updated", "stagnation_rule.deleted"}
	if err != nil || !slices.Equal(actions, want) {
		t.Errorf("actions %v (%v), want %v", actions, err, want)
	}
}

func TestAnotherFirmsRulesReturn404(t *testing.T) {
	t.Parallel()

	fx := newStagnationFixture(t)
	foreign := firmRule(t, fx.firmB, "", 90)
	admin := fx.admin.Client()

	admin.Put(rulePath(foreign.ID), url.Values{"days": {"30"}}).AssertNotFound()
	admin.Delete(rulePath(foreign.ID)).AssertNotFound()
	for _, row := range admin.Get(rulesPath).Prop[[]ruleRow]("rules") {
		if row.ID == foreign.ID {
			t.Error("another firm's rule is listed")
		}
	}
	if got, err := model.Find[models.StagnationRule](fx.firmB.Client.Context(), foreign.ID); err != nil || got.Days != 90 {
		t.Errorf("foreign rule %+v (%v)", got, err)
	}
}
