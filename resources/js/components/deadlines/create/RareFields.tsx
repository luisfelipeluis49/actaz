import { Reveal } from '../../motion';
import { FormField, Input, Select } from '../../ui';
import { DOUBLING } from '../DeadlineFields';
import { MoreOptions, WIDE } from '../FormDialog';
import { type CourtOption, portalTriggers } from './options';
import type { DeadlineFactsForm } from './useDeadlineCreateForm';

/** The fields few deadlines need: the court, doubled time and the portal intimation of the same act. */

type Props = { f: DeadlineFactsForm };

const CRIMINAL_DOUBLING_HINT =
    'No processo penal só a Defensoria Pública conta prazo em dobro, a partir da intimação pessoal (LC 80/1994, arts. 44, I, 89, I, e 128, I). As hipóteses do CPC não se aplicam.';

const DOUBLING_HINT =
    'Escolha apenas quando a contagem em dobro se aplicar ao caso; o sistema nunca presume. As hipóteses não se acumulam (o prazo é dobrado uma única vez) e não valem nos Juizados Especiais nem quando a lei fixa prazo próprio.';

function CourtField({ f, courts }: Props & { courts: CourtOption[] }) {
    const { data, setData, errors } = f.form;
    const code = f.selectedCase?.court_ref;
    const ownCourt = courts.find((court) => court.code === code)?.label ?? code;
    return (
        <FormField
            id="court_ref"
            label="Tribunal"
            error={errors.court_ref}
            hint={
                ownCourt
                    ? `Sem escolha, vale o do processo: ${ownCourt}.`
                    : 'O calendário forense do tribunal escolhido entra no cálculo.'
            }
            className={WIDE}
        >
            <Select
                value={data.court_ref}
                onChange={(e) => setData('court_ref', e.target.value)}
                placeholder={ownCourt ? 'O do processo' : 'Tribunal não informado'}
                className="truncate"
                options={courts.map((c) => ({ value: c.code, label: c.label }))}
            />
        </FormField>
    );
}

function DoublingField({ f }: Props) {
    const { data, setData, errors } = f.form;
    const hint = data.kind === 'criminal' ? CRIMINAL_DOUBLING_HINT : DOUBLING_HINT;
    return (
        <Reveal className={WIDE}>
            <FormField
                id="doubled_reason"
                label="Prazo em dobro"
                error={errors.doubled_reason}
                hint={data.doubled_reason === '' ? undefined : hint}
            >
                <Select
                    value={data.doubled_reason}
                    onChange={(e) => setData('doubled_reason', e.target.value)}
                    className="truncate"
                    options={DOUBLING[data.kind]}
                />
            </FormField>
        </Reveal>
    );
}

function PortalFields({ f }: Props) {
    const { data, setData, errors } = f.form;
    return (
        <Reveal className={WIDE}>
            <fieldset aria-describedby="alternate-hint" className="grid gap-x-4 gap-y-3 sm:grid-cols-2">
                <legend className="text-sm font-medium text-foreground">Mesma intimação pelo portal</legend>
                <p
                    id="alternate-hint"
                    className={`${WIDE} mt-1.5 text-[0.8125rem] leading-relaxed text-foreground-muted`}
                >
                    Se o ato também foi intimado pelo portal do tribunal, informe aqui: as duas datas são calculadas e a
                    mais cedo é adotada (Tema 1.180 STJ × Res. CNJ 455/2022).
                </p>
                <FormField id="alternate_trigger_kind" label="Tipo" error={errors.alternate_trigger_kind}>
                    <Select
                        value={data.alternate_trigger_kind}
                        onChange={(e) => setData('alternate_trigger_kind', e.target.value)}
                        placeholder="Não houve"
                        options={portalTriggers(data.kind)}
                    />
                </FormField>
                <FormField id="alternate_trigger_date" label="Data no portal" error={errors.alternate_trigger_date}>
                    <Input
                        type="date"
                        value={data.alternate_trigger_date}
                        onChange={(e) => setData('alternate_trigger_date', e.target.value)}
                    />
                </FormField>
            </fieldset>
        </Reveal>
    );
}

const RARE = ['court_ref', 'doubled_reason', 'alternate_trigger_kind', 'alternate_trigger_date'] as const;

export function RareFields({ f, courts }: Props & { courts: CourtOption[] }) {
    const { data, errors } = f.form;
    const holds = RARE.some((field) => data[field] !== '' || Boolean(errors[field]));
    const procedural = data.kind !== 'substantive';
    return (
        <MoreOptions holds={holds} about={procedural ? 'tribunal, prazo em dobro, portal' : 'tribunal'}>
            <CourtField f={f} courts={courts} />
            {procedural && <DoublingField f={f} />}
            {f.offersPortal && <PortalFields f={f} />}
        </MoreOptions>
    );
}
