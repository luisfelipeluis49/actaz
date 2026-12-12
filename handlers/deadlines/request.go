package deadlines

import (
	"strings"

	"go.laravel.com/date"
	"go.laravel.com/validation"
	"go.laravel.com/web"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/support/courtref"
	"github.com/luisfelipeluis49/actaz/support/deadlinecalc"
	engine "github.com/luisfelipeluis49/actaz/support/deadlines"
)

const (
	msgCourtRef  = "Informe o tribunal no formato J.TR do número CNJ (ex.: 8.26 para o TJSP)."
	msgNotPortal = "Escolha uma intimação pelo portal: consulta, intimação tácita ou citação eletrônica confirmada."
	msgSTF       = "No STF, o prazo do advogado particular corre da publicação no DJe (Res. STF 700/2020, art. 3º). Para usar " +
		"intimação eletrônica ou ciência tácita, indique que a parte tem prerrogativa de intimação pessoal."
)

// fieldError is a refusal of one form field.
type fieldError struct{ field, message string }

// courtRefValue is a parsed J.TR reference.
type courtRefValue = courtref.Ref

// codeOf is the J.TR code of a reference, nil when it names no court.
func codeOf(ref courtref.Ref) *string {
	code, ok := ref.Code()
	if !ok {
		return nil
	}

	return &code
}

func (e fieldError) invalid() error {
	var errs validation.Errors
	errs.Add(e.field, e.message)

	return &web.InputError{Fields: errs}
}

// explicitCourt is the trimmed J.TR reference of the form, nil when blank.
func explicitCourt(value *string) *string {
	if value == nil {
		return nil
	}
	if text := strings.TrimSpace(*value); text != "" {
		return &text
	}

	return nil
}

// alternateTrigger is the portal intimation of the same act (#103, F3) from the
// form: both fields or neither.
func alternateTrigger(kind *string, day *date.Date) (*engine.AlternateTrigger, *fieldError) {
	switch {
	case kind == nil && day == nil:
		return nil, nil
	case kind != nil && day != nil && engine.TriggerKind(*kind).IsPortal():
		return &engine.AlternateTrigger{Kind: engine.TriggerKind(*kind), Date: *day}, nil
	case kind != nil && day != nil:
		return nil, &fieldError{"alternate_trigger_kind", msgNotPortal}
	case kind != nil:
		return nil, &fieldError{"alternate_trigger_date", "Informe a data da intimação pelo portal."}
	}

	return nil, &fieldError{"alternate_trigger_kind", "Escolha o tipo da intimação pelo portal."}
}

// stfChannelError is #104, H2 (Res. STF 700/2020, art. 3º §§1º–2º): at the STF a
// private party's deadline runs from the DJe publication; electronic intimation
// and tacit ciência are only for a party with the prerogative of personal
// intimation, which the user must state.
func stfChannelError(court courtref.Ref, trigger engine.TriggerKind, alt *engine.AlternateTrigger, personal bool) string {
	portal := trigger.IsPortal() || alt != nil
	if int(court.Segment) == engine.STFSegment && portal && !personal {
		return msgSTF
	}

	return ""
}

// buildRequest builds the engine request, validating the optional court
// reference (J.TR).
func buildRequest(in StoreInput, c *models.LegalCase) (engine.Request, error) {
	explicit := explicitCourt(in.CourtRef)
	if explicit != nil {
		if _, ok := courtref.Parse(*explicit); !ok {
			return engine.Request{}, fieldError{"court_ref", msgCourtRef}.invalid()
		}
	}
	alt, refusal := alternateTrigger(in.AlternateTriggerKind, in.AlternateTriggerDate)
	if refusal != nil {
		return engine.Request{}, refusal.invalid()
	}
	court := deadlinecalc.CourtFor(explicit, c)
	if msg := stfChannelError(court, engine.TriggerKind(in.TriggerKind), alt, in.PersonalIntimation != nil && *in.PersonalIntimation); msg != "" {
		return engine.Request{}, fieldError{"trigger_kind", msg}.invalid()
	}

	return requestOf(in, court, alt), nil
}

func requestOf(in StoreInput, court courtref.Ref, alt *engine.AlternateTrigger) engine.Request {
	req := engine.Request{
		Kind: engine.Kind(in.Kind), TriggerKind: engine.TriggerKind(in.TriggerKind), TriggerDate: *in.TriggerDate,
		Length: *in.Length, Unit: engine.LengthUnit(in.Unit), Court: court, SoftOffsetDays: *in.SoftOffsetDays, Alternate: alt,
	}
	if in.DoubledReason != nil {
		req.DoubledReason = engine.DoubledReason(*in.DoubledReason)
	}
	if req.Kind == engine.Substantive && in.SubstantiveNature != nil {
		req.SubstantiveNature = engine.Nature(*in.SubstantiveNature)
	}

	return req
}
