import { nfseTaxText } from '../../../i18n/nfse-tax';
import { FormField, Input, Notice, Select } from '../../ui';
import { brDate, type NfseFixedIssForm, type NfsePreview } from './invoicing-types';
import { dayFits, type PreviewState } from './useNfsePreview';

const t = nfseTaxText.noteQuestions;

type Props = { preview: NfsePreview; state: PreviewState };

function ServiceDateField({ preview, state }: Props) {
    const days = preview.note_questions.service_date;
    if (!days) return null;
    const { first, last, required } = days;
    const { service_date: typed } = state.answers;
    const error = dayFits(typed, days) ? undefined : t.dayOutside(brDate(first), brDate(last));
    return (
        <FormField label={t.day} hint={required ? t.dayRequired : t.dayOptional} error={error} className="max-w-sm">
            <Input
                type="date"
                min={first}
                max={last}
                required={required}
                value={typed ?? ''}
                onChange={(e) => state.answer({ service_date: e.target.value || null })}
            />
        </FormField>
    );
}

function FixedIssField({ preview, state }: Props) {
    const refused = preview.note_questions.fixed_iss;
    if (!refused) return null;
    return (
        <FormField label={t.rate} hint={t.rateHint(brDate(refused.zero_refused_on))}>
            <Select
                value={state.answers.fixed_iss_form ?? ''}
                onChange={(e) => state.answer({ fixed_iss_form: (e.target.value || null) as NfseFixedIssForm | null })}
            >
                <option value="">{t.rateUnset}</option>
                <option value="five">{t.rateFive}</option>
                <option value="zero">{t.rateZero}</option>
            </Select>
        </FormField>
    );
}

/** Only what the issuer asks for this note, with the cost of a late one beside the day that decides it. */
export function NfseNoteQuestions(props: Props) {
    const { service_date: day, fixed_iss: rate, late_notice: late } = props.preview.note_questions;
    if (!day && !rate && !late) return null;
    return (
        <section aria-label={t.title} className="grid gap-3 rounded-control border border-border p-3">
            <p className="text-sm font-semibold text-foreground">{t.title}</p>
            <ServiceDateField {...props} />
            {late && (
                <Notice tone="warning" role="status">
                    {late}
                </Notice>
            )}
            <FixedIssField {...props} />
        </section>
    );
}
