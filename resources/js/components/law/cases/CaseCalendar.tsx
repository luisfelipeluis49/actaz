import { Link, useForm, usePage } from '@inertiajs/react';
import { useState } from 'react';

import { Button, FormField, Notice, Section, Select } from '@/components/ui';

import { formatPlainDateBR } from '../../deadlines/calculation';
import { type CourtOption, placeOptions } from '../../deadlines/create/options';
import { FormDialog, WIDE } from '../../deadlines/FormDialog';
import { linkClass } from '../../deadlines/surface';

interface OtherPlaceRow {
    id: number;
    title: string;
    fatal_deadline: string;
    /** `null` when it was counted without a comarca. */
    counted_with: string | null;
    /** `null` when nobody knows that the later date of the comarca would be right. */
    fatal_date: string | null;
    /** Whose calendar the act behind the deadline has. */
    act_place: 'case' | 'tribunal' | 'unknown';
    can_correct: boolean;
}

/** The comarca whose holidays the deadlines of the case count (#519). */
export interface CalendarPlace {
    code: string | null;
    name: string | null;
    /** A person chose it; otherwise it is the comarca written on the case. */
    answered: boolean;
    asks_place: boolean;
    /** On appeal it is not in its comarca, and none counts. */
    in_comarca: boolean;
    can_change: boolean;
    court: string | null;
    units: CourtOption[];
    counted_elsewhere: OtherPlaceRow[];
}

const useCalendarPlace = () => usePage<{ calendar_place?: CalendarPlace | null }>().props.calendar_place;

function PlaceDialog({ caseId, place, onClose }: { caseId: number; place: CalendarPlace; onClose: () => void }) {
    const form = useForm({ case_place: place.answered ? (place.code ?? '') : '' });
    const save = () =>
        form.put(`/erp/juridico/cases/${caseId}/calendario`, { preserveScroll: true, onSuccess: onClose });
    return (
        <FormDialog
            title="Comarca do calendário de prazos"
            description="Os feriados do lugar entram no cálculo dos próximos prazos. Os prazos já cadastrados não mudam."
            form={form}
            onSubmit={save}
            onClose={onClose}
            submitLabel="Salvar comarca"
        >
            <FormField
                id="case_place"
                label="Em que comarca o processo corre?"
                error={form.errors.case_place}
                hint="Em recurso, é a sede do tribunal."
                className={WIDE}
            >
                <Select
                    value={form.data.case_place}
                    onChange={(event) => form.setData('case_place', event.target.value)}
                    placeholder="A do cadastro do processo"
                    className="truncate"
                    options={placeOptions(place.court ?? '', place.units)}
                />
            </FormField>
        </FormDialog>
    );
}

function origin({ name, answered, asks_place, in_comarca }: CalendarPlace): string {
    if (!in_comarca) {
        return 'Pelo cadastro, o processo não está na primeira instância: os feriados municipais não entram no cálculo.';
    }
    if (asks_place) return 'Os feriados municipais não entram no cálculo até alguém dizer onde o processo corre.';
    if (name === null) return 'Escolhido “outro lugar, fora da lista”: os feriados municipais não entram no cálculo.';
    return answered ? 'Escolhida por uma pessoa do escritório.' : 'É a comarca do cadastro do processo.';
}

/** Which comarca counts, and the way to change it. Nothing when the court has no places of its own. */
export default function CaseCalendar({ caseId }: { caseId: number }) {
    const place = useCalendarPlace();
    const [open, setOpen] = useState(false);
    if (!place) return null;
    return (
        <Section
            title="Calendário dos prazos"
            id="case-calendar"
            actions={
                place.can_change &&
                place.in_comarca && (
                    <Button variant="secondary" size="sm" onClick={() => setOpen(true)}>
                        {place.asks_place ? 'Informar comarca' : 'Alterar comarca'}
                    </Button>
                )
            }
        >
            <p className="text-sm font-medium text-foreground">
                {place.name ?? (place.in_comarca ? 'Comarca não definida' : 'Sem comarca')}
            </p>
            <p className="mt-0.5 text-sm text-foreground-muted">{origin(place)}</p>
            {open && <PlaceDialog caseId={caseId} place={place} onClose={() => setOpen(false)} />}
        </Section>
    );
}

const withPlace = (name: string | null) => (name === null ? 'sem comarca' : `com ${name}`);

/** Both dates. A later one is never on offer for an act that may come from another place, such as a câmara. */
function dates(row: OtherPlaceRow, name: string | null): string {
    const now = `${withPlace(row.counted_with)}, prazo fatal ${formatPlainDateBR(row.fatal_deadline)}`;
    const right = row.fatal_date === null ? null : formatPlainDateBR(row.fatal_date);
    if (row.act_place === 'tribunal') return `${now}; pelo órgão do ato, sem comarca, ${right}`;
    const both = right === null ? now : `${now}; ${withPlace(name)}, ${right}`;
    return row.act_place === 'unknown' ? `${both}; confira o órgão` : both;
}

const CORRECTION = { case: '?calendario=processo', tribunal: '?calendario=tribunal', unknown: '' };

function rowPath({ id, act_place, can_correct }: OtherPlaceRow): string {
    const page = `/erp/juridico/prazos/${id}`;
    return can_correct ? `${page}/correcao${CORRECTION[act_place]}` : page;
}

/** Open deadlines whose date would be another one with the calendar of their act. A person corrects each of them. */
export function CountedElsewhere() {
    const place = useCalendarPlace();
    if (!place || place.counted_elsewhere.length === 0) return null;
    const rows = place.counted_elsewhere;
    return (
        <Notice
            tone="warning"
            titleAs="h2"
            title={
                rows.length === 1
                    ? '1 prazo foi contado com o calendário de outro lugar'
                    : `${rows.length} prazos foram contados com o calendário de outro lugar`
            }
        >
            <p className="mt-0.5">Nenhuma data muda sozinha. Confira onde o prazo corre e corrija se for o caso.</p>
            <ul className="mt-2 space-y-1.5">
                {rows.map((row) => (
                    <li key={row.id} className="wrap-anywhere">
                        <Link href={rowPath(row)} className={linkClass}>
                            {row.title}
                        </Link>{' '}
                        <span className="tabular-nums">{dates(row, place.name)}</span>
                    </li>
                ))}
            </ul>
        </Notice>
    );
}
