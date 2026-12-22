import { useForm } from '@inertiajs/react';
import { type FormEvent, useRef } from 'react';

import { Swap, Unfold } from '../../motion';
import { Avatar, Button, cn, FormField, Section, Select } from '../../ui';
import { useFocusOnError } from '../FormDialog';
import { type DeadlineDetail, deadlinePath } from './types';

type Member = { id: number; name: string };

function AssignForm({ deadline, members, close }: { deadline: DeadlineDetail; members: Member[]; close: () => void }) {
    const form = useForm({ assignee_id: deadline.assignee_id ? String(deadline.assignee_id) : '' });
    const ref = useRef<HTMLFormElement>(null);
    useFocusOnError(ref, form);
    const submit = (event: FormEvent) => {
        event.preventDefault();
        form.post(`${deadlinePath(deadline.id)}/atribuicao`, { preserveScroll: true, onSuccess: close });
    };
    return (
        <form ref={ref} onSubmit={submit} noValidate className="space-y-4">
            <FormField
                id="assignee_id"
                label="Advogado responsável"
                error={form.errors.assignee_id}
                hint="Somente advogados ativos, com acesso a este processo."
            >
                <Select
                    value={form.data.assignee_id}
                    onChange={(e) => form.setData('assignee_id', e.target.value)}
                    placeholder="Selecione…"
                    options={members.map(({ id, name }) => ({ value: String(id), label: name }))}
                />
            </FormField>
            <div className="flex justify-end gap-2">
                <Button variant="ghost" size="sm" onClick={close}>
                    Cancelar
                </Button>
                <Button type="submit" size="sm" loading={form.processing}>
                    Salvar responsável
                </Button>
            </div>
        </form>
    );
}

function Nobody() {
    return (
        <span
            aria-hidden="true"
            className="size-9 shrink-0 rounded-full border border-dashed border-border-strong bg-surface-subtle"
        />
    );
}

type AssigneeCardProps = {
    deadline: DeadlineDetail;
    members: Member[];
    canAssign: boolean;
    open: boolean;
    onOpenChange: (open: boolean) => void;
};

/** The button beside the name turns into the choice of someone else. */
function Reassign({ deadline, members, open, onOpenChange }: Omit<AssigneeCardProps, 'canAssign'>) {
    return (
        <div className={cn(open && 'basis-full')}>
            <Unfold
                label="Escolher responsável"
                open={open}
                onOpenChange={onOpenChange}
                className="rounded-card border border-border bg-surface"
                trigger={(props) => (
                    <Button {...props} variant="secondary" size="sm">
                        {deadline.assignee_name ? 'Trocar' : 'Atribuir'}
                    </Button>
                )}
            >
                {(close) => <AssignForm deadline={deadline} members={members} close={close} />}
            </Unfold>
        </div>
    );
}

/** Who does the work. */
export function AssigneeCard({ canAssign, ...reassign }: AssigneeCardProps) {
    const name = reassign.deadline.assignee_name;
    return (
        <Section title="Responsável">
            <div className="flex flex-wrap items-center gap-x-3 gap-y-4">
                {name ? <Avatar name={name} size="md" /> : <Nobody />}
                <p className={cn('min-w-0 flex-1 text-sm', name ? 'font-semibold' : 'text-foreground-muted')}>
                    <Swap value={name}>{name ?? 'Sem responsável'}</Swap>
                </p>
                {canAssign && <Reassign {...reassign} />}
            </div>
        </Section>
    );
}
