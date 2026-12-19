import { router } from '@inertiajs/react';
import { type FormEvent, useState } from 'react';

import { Button, Card, FormField, Select } from '@/components/ui';

import { stagnationStrings as t } from '../../i18n/stagnation';

export interface StagnationFilterValues {
    scope: string;
    status: string;
    practice_area: string | null;
}

interface Props {
    filters: StagnationFilterValues;
    practiceAreas: { value: string; label: string }[];
}

/** Scope / status / practice-area filters for the stalled-cases list (#31). */
export default function StagnationFilters({ filters, practiceAreas }: Props) {
    const [scope, setScope] = useState(filters.scope);
    const [alertStatus, setAlertStatus] = useState(filters.status);
    const [area, setArea] = useState(filters.practice_area ?? '');

    const applyFilters = (event: FormEvent) => {
        event.preventDefault();
        const query: Record<string, string> = { scope, status: alertStatus };
        if (area) query.practice_area = area;
        router.get('/erp/juridico/processos-parados', query, { preserveState: true });
    };

    return (
        <Card as="div" className="mb-4 p-4">
            <form onSubmit={applyFilters} aria-label={t.filters.label} className="flex flex-wrap items-end gap-3">
                <FormField id="stagnation-scope" label={t.filters.scope}>
                    <Select value={scope} onChange={(e) => setScope(e.target.value)}>
                        <option value="mine">{t.filters.mine}</option>
                        <option value="all">{t.filters.all}</option>
                    </Select>
                </FormField>
                <FormField id="stagnation-status" label={t.filters.status}>
                    <Select value={alertStatus} onChange={(e) => setAlertStatus(e.target.value)}>
                        <option value="open">{t.filters.open}</option>
                        <option value="dismissed">{t.filters.dismissed}</option>
                    </Select>
                </FormField>
                <FormField id="stagnation-area" label={t.filters.practiceArea}>
                    <Select
                        value={area}
                        onChange={(e) => setArea(e.target.value)}
                        placeholder={t.filters.anyArea}
                        options={practiceAreas}
                    />
                </FormField>
                <Button type="submit">{t.filters.apply}</Button>
            </form>
        </Card>
    );
}
