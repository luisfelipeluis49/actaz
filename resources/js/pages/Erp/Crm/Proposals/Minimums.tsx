import { Head } from '@inertiajs/react';
import { useState } from 'react';

import { CrmIcon } from '../../../../components/crm/icons';
import { FirmUfDialog, MinimumDialog } from '../../../../components/crm/proposals/MinimumDialogs';
import { MINIMUM_FILTERS, MinimumsTable } from '../../../../components/crm/proposals/MinimumsTable';
import type { Minimum } from '../../../../components/crm/proposals/types';
import { useLocalFilters } from '../../../../components/crm/useLocalFilters';
import { Button, EmptyState } from '../../../../components/ui';
import { minimumText as text } from '../../../../i18n/proposals';
import ErpLayout from '../../../../layouts/ErpLayout';

interface Props {
    firm: { name: string };
    minimums: Minimum[];
    states: string[];
    default_uf: string | null;
}

/** What is open over the table: the service of a dialog stays while the dialog folds back. */
function useDialogs() {
    const [open, setOpen] = useState<'service' | 'uf' | null>(null);
    const [form, setForm] = useState<{ minimum?: Minimum; turn: number }>({ turn: 0 });
    const edit = (minimum?: Minimum) => {
        setForm(({ turn }) => ({ minimum, turn: turn + 1 }));
        setOpen('service');
    };
    return { open, form, edit, setUf: () => setOpen('uf'), close: () => setOpen(null) };
}

export default function Minimums({ firm, minimums, states, default_uf }: Props) {
    const dialogs = useDialogs();
    const filters = useLocalFilters(MINIMUM_FILTERS);
    const shared = { states, defaultUf: default_uf, onClose: dialogs.close };
    return (
        <ErpLayout
            firmName={firm.name}
            title={text.title}
            description={<p>{text.summary(minimums.length)}</p>}
            actions={
                <>
                    <Button variant="secondary" onClick={dialogs.setUf}>
                        {text.firmUf(default_uf)}
                    </Button>
                    <Button onClick={() => dialogs.edit()}>{text.add}</Button>
                </>
            }
        >
            <Head title={text.title} />
            {minimums.length > 0 ? (
                <MinimumsTable minimums={minimums} filters={filters} onEdit={dialogs.edit} />
            ) : (
                <EmptyState icon={<CrmIcon name="percent" className="size-5" />} title={text.none}>
                    {text.noneHint}
                </EmptyState>
            )}
            <MinimumDialog
                key={dialogs.form.turn}
                {...shared}
                open={dialogs.open === 'service'}
                minimum={dialogs.form.minimum}
            />
            <FirmUfDialog key={`uf-${default_uf}`} {...shared} open={dialogs.open === 'uf'} />
        </ErpLayout>
    );
}
