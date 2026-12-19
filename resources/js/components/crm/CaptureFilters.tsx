import { router } from '@inertiajs/react';
import { type FormEvent, useState } from 'react';
import { captureText } from '../../i18n/capture';
import { Button, FormField, Select } from '../ui';

export interface MemberOption {
    user_id: number;
    name: string;
}

export interface CaptureFilterValues {
    canal: string | null;
    status: string | null;
    atribuido: string | null;
    duplicado: boolean;
    resposta: boolean;
}

const channelKeys = ['website_form', 'website_chatbot', 'whatsapp', 'client_portal', 'manual'] as const;
const channelOptions = channelKeys.map((value) => ({ value, label: captureText.channels[value] }));
const statusOptions = (['pending', 'handled'] as const).map((value) => ({ value, label: captureText.statuses[value] }));

type FilterValues = { canal: string; status: string; atribuido: string; duplicado: boolean; resposta: boolean };

const emptyFilters: FilterValues = { canal: '', status: '', atribuido: '', duplicado: false, resposta: false };

function applyFilters(values: FilterValues) {
    const params: Record<string, string> = {};
    if (values.canal) params.canal = values.canal;
    if (values.status) params.status = values.status;
    if (values.atribuido) params.atribuido = values.atribuido;
    if (values.duplicado) params.duplicado = '1';
    if (values.resposta) params.resposta = '1';
    router.get('/erp/crm/captura', params, { preserveState: true, preserveScroll: true });
}

function useFilterState(filters: CaptureFilterValues) {
    const [values, setValues] = useState<FilterValues>({
        canal: filters.canal ?? '',
        status: filters.status ?? '',
        atribuido: filters.atribuido ?? '',
        duplicado: filters.duplicado,
        resposta: filters.resposta,
    });
    const set = <K extends keyof FilterValues>(key: K, value: FilterValues[K]) =>
        setValues((current) => ({ ...current, [key]: value }));
    const apply = (e: FormEvent) => {
        e.preventDefault();
        applyFilters(values);
    };
    const clear = () => {
        setValues(emptyFilters);
        router.get('/erp/crm/captura');
    };
    return { values, set, apply, clear };
}

type FilterState = ReturnType<typeof useFilterState>;

const checkboxClass = 'ax-focus-ring size-4 rounded accent-primary';

function MarkerFilters({ state }: { state: FilterState }) {
    return (
        <div className="space-y-1.5 text-sm text-foreground">
            <label className="flex items-center gap-2">
                <input
                    type="checkbox"
                    checked={state.values.duplicado}
                    onChange={(e) => state.set('duplicado', e.target.checked)}
                    className={checkboxClass}
                />
                <span>{captureText.filters.onlyDuplicates}</span>
            </label>
            <label className="flex items-center gap-2">
                <input
                    type="checkbox"
                    checked={state.values.resposta}
                    onChange={(e) => state.set('resposta', e.target.checked)}
                    className={checkboxClass}
                />
                <span>{captureText.filters.onlyNeedsReply}</span>
            </label>
        </div>
    );
}

function AssignedFilter({ state, members }: { state: FilterState; members: MemberOption[] }) {
    return (
        <FormField label={captureText.filters.assigned}>
            <Select value={state.values.atribuido} onChange={(e) => state.set('atribuido', e.target.value)}>
                <option value="">{captureText.assignedFilters.all}</option>
                <option value="me">{captureText.assignedFilters.me}</option>
                <option value="unassigned">{captureText.assignedFilters.unassigned}</option>
                {members.map((m) => (
                    <option key={m.user_id} value={String(m.user_id)}>
                        {m.name}
                    </option>
                ))}
            </Select>
        </FormField>
    );
}

/** Inbox filters (GET): channel, status, assignee and the duplicate / needs-reply markers. */
export function CaptureFilters({ filters, members }: { filters: CaptureFilterValues; members: MemberOption[] }) {
    const state = useFilterState(filters);
    return (
        <form
            onSubmit={state.apply}
            className="grid grid-cols-1 items-end gap-3 rounded-card border border-border bg-surface p-4 shadow-elev-1 md:grid-cols-5"
        >
            <FormField label={captureText.filters.channel}>
                <Select
                    value={state.values.canal}
                    onChange={(e) => state.set('canal', e.target.value)}
                    placeholder={captureText.channels.all}
                    options={channelOptions}
                />
            </FormField>
            <FormField label={captureText.filters.status}>
                <Select
                    value={state.values.status}
                    onChange={(e) => state.set('status', e.target.value)}
                    placeholder={captureText.statuses.all}
                    options={statusOptions}
                />
            </FormField>
            <AssignedFilter state={state} members={members} />
            <MarkerFilters state={state} />
            <div className="flex justify-end gap-2">
                <Button variant="secondary" onClick={state.clear}>
                    {captureText.filters.clear}
                </Button>
                <Button type="submit">{captureText.filters.apply}</Button>
            </div>
        </form>
    );
}
