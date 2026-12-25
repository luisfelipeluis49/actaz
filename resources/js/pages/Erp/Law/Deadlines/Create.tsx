import { Head, Link } from '@inertiajs/react';
import { useRef } from 'react';

import { CaseField, CountsFrom, WhatItIs, WhoCares } from '../../../../components/deadlines/create/CreateFields';
import type { CaseOption, CourtOption } from '../../../../components/deadlines/create/options';
import { PreviewPanel } from '../../../../components/deadlines/create/PreviewPanel';
import { useDeadlineCreateForm } from '../../../../components/deadlines/create/useDeadlineCreateForm';
import { Refusal, useFocusOnError } from '../../../../components/deadlines/FormDialog';
import { Button, buttonClasses } from '../../../../components/ui';
import ErpLayout from '../../../../layouts/ErpLayout';

interface Props {
    firm: { id: number; name: string };
    cases: CaseOption[];
    /** The case of the page this form was opened from. */
    selected_case_id: number | null;
    courts: CourtOption[];
}

type CreateFormProps = Pick<Props, 'cases' | 'courts'> & { f: ReturnType<typeof useDeadlineCreateForm> };

function CreateForm({ f, cases, courts }: CreateFormProps) {
    const ref = useRef<HTMLFormElement>(null);
    useFocusOnError(ref, f.form);
    return (
        <form
            ref={ref}
            onSubmit={f.submit}
            noValidate
            data-surface="solid"
            className="rounded-card border border-border bg-surface text-foreground shadow-elev-1"
        >
            <WhatItIs f={f}>
                <CaseField f={f} cases={cases} />
            </WhatItIs>
            <CountsFrom f={f} courts={courts} />
            <WhoCares f={f} />
            <div className="flex flex-wrap items-center justify-end gap-2 rounded-b-card border-t border-border bg-surface-subtle/60 px-5 py-4 sm:px-6">
                <Refusal form={f.form} />
                <Link href="/erp/juridico/prazos" className={buttonClasses('secondary')}>
                    Cancelar
                </Link>
                <Button type="submit" loading={f.form.processing}>
                    Salvar prazo
                </Button>
            </div>
        </form>
    );
}

export default function DeadlinesCreate({ firm, cases, selected_case_id, courts }: Props) {
    const f = useDeadlineCreateForm(cases, selected_case_id);
    return (
        <ErpLayout firmName={firm.name} title="Novo prazo" description="O cálculo aparece enquanto você preenche.">
            <Head title="Novo prazo — ActaZ" />
            <div className="grid items-start gap-5 xl:grid-cols-[minmax(0,1fr)_24rem] 2xl:grid-cols-[minmax(0,1fr)_28rem]">
                <CreateForm f={f} cases={cases} courts={courts} />
                <PreviewPanel {...f.live} missing={f.missing} />
            </div>
        </ErpLayout>
    );
}
