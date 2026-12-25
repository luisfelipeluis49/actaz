import { useForm } from '@inertiajs/react';
import { type FormEvent, useRef } from 'react';

import { Swap, Unfold } from '../../motion';
import { Avatar, Button, cn, Section } from '../../ui';
import { PeopleSelect } from '../AssigneePicker';
import { useFocusOnError } from '../FormDialog';
import type { People } from '../useCasePeople';
import { type DeadlineDetail, deadlinePath } from './types';

function AssignForm({ deadline, people, close }: { deadline: DeadlineDetail; people: People; close: () => void }) {
    // Someone who can no longer do the work is not offered, so nobody is chosen yet.
    const present = deadline.needs_assignee ? null : deadline.assignee_id;
    const form = useForm({ assignee_id: present ? String(present) : '', add_to_team: false });
    const ref = useRef<HTMLFormElement>(null);
    useFocusOnError(ref, form);
    const submit = (event: FormEvent) => {
        event.preventDefault();
        form.post(`${deadlinePath(deadline.id)}/atribuicao`, { preserveScroll: true, onSuccess: close });
    };
    return (
        <form ref={ref} onSubmit={submit} noValidate className="space-y-4">
            <PeopleSelect
                label="Advogado responsável"
                hint="Quem cuida de prazos e tem acesso a este processo."
                placeholder="Selecione…"
                people={people}
                value={form.data.assignee_id}
                addToTeam={form.data.add_to_team}
                error={form.errors.assignee_id}
                onChange={(assignee_id, add_to_team) => form.setData({ assignee_id, add_to_team })}
            />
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
    people: People;
    canAssign: boolean;
    open: boolean;
    onOpenChange: (open: boolean) => void;
};

/** The button beside the name turns into the choice of someone else. */
function Reassign({ deadline, people, open, onOpenChange }: Omit<AssigneeCardProps, 'canAssign'>) {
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
                {(close) => <AssignForm deadline={deadline} people={people} close={close} />}
            </Unfold>
        </div>
    );
}

/** Who does the work. */
export function AssigneeCard({ canAssign, ...reassign }: AssigneeCardProps) {
    const { assignee_name: name, needs_assignee } = reassign.deadline;
    return (
        <Section title="Responsável">
            <div className="flex flex-wrap items-center gap-x-3 gap-y-4">
                {name ? <Avatar name={name} size="md" /> : <Nobody />}
                <p className={cn('min-w-0 flex-1 text-sm', name ? 'font-semibold' : 'text-foreground-muted')}>
                    <Swap value={name}>{name ?? 'Sem responsável'}</Swap>
                </p>
                {canAssign && <Reassign {...reassign} />}
            </div>
            {needs_assignee && (
                <p className="mt-3 text-sm font-medium text-warning-emphasis">
                    {name
                        ? 'Este prazo precisa de novo responsável: esta pessoa não pode mais cuidar dele.'
                        : 'Ninguém responde por este prazo ainda: escolha uma pessoa.'}
                </p>
            )}
        </Section>
    );
}
