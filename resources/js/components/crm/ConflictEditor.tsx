import { useState } from 'react';

import { conflictText as text } from '../../i18n/crm';
import { Lively, Unfold } from '../motion';
import { Badge, Button, Dialog, FormField, Input, Notice, Textarea } from '../ui';
import { CrmIcon } from './icons';
import { type ConflictBlock, ConflictResults } from './ConflictResults';
import { type ConflictEditorModel, type Party, type Report, useConflictEditor } from './useConflictEditor';

type Model = { editor: ConflictEditorModel };

function PartyRow({ editor, party }: Model & { party: Party }) {
    return (
        <li className="flex min-h-11 items-center justify-between gap-3 py-1.5">
            <span className="flex min-w-0 flex-wrap items-center gap-2 [overflow-wrap:anywhere]">
                {party.name}
                {party.has_document && <Badge>{text.documentSaved}</Badge>}
            </span>
            {editor.state?.editable && (
                <Button
                    variant="ghost"
                    size="sm"
                    className="w-8 !px-0 text-foreground-muted"
                    aria-label={text.remove(party.name)}
                    title={text.remove(party.name)}
                    disabled={editor.busy}
                    onClick={() => editor.act('delete', `${editor.partyPath}/${party.id}`)}
                >
                    <CrmIcon name="remove" />
                </Button>
            )}
        </li>
    );
}

function PartyList({ editor }: Model) {
    const parties = editor.state?.parties ?? [];
    if (parties.length === 0) return <p className="text-foreground-muted">{text.emptyParties}</p>;
    return (
        <Lively className="divide-y divide-border">
            {parties.map((party) => (
                <PartyRow key={party.id} editor={editor} party={party} />
            ))}
        </Lively>
    );
}

function AddPartyForm({ editor, close }: Model & { close: () => void }) {
    const { add, prefix, busy } = editor;
    return (
        <form className="space-y-4" onSubmit={(event) => editor.addParty(event, close)}>
            <div className="grid gap-4 sm:grid-cols-2">
                <FormField id={`${prefix}-name`} label={text.name} error={add.errors.party_name} required>
                    <Input
                        value={add.data.party_name}
                        onChange={(event) => add.setData('party_name', event.target.value)}
                        maxLength={255}
                    />
                </FormField>
                <FormField id={`${prefix}-document`} label={text.document} error={add.errors.document}>
                    <Input
                        value={add.data.document}
                        onChange={(event) => add.setData('document', event.target.value)}
                        maxLength={24}
                        inputMode="numeric"
                        autoComplete="off"
                    />
                </FormField>
            </div>
            <div className="flex justify-end gap-2">
                <Button variant="ghost" size="sm" onClick={close}>
                    {text.cancel}
                </Button>
                <Button type="submit" size="sm" disabled={busy}>
                    {text.add}
                </Button>
            </div>
        </form>
    );
}

function AddParty({ editor }: Model) {
    return (
        <Unfold
            label={text.addParty}
            className="rounded-card border border-border bg-surface-subtle"
            trigger={(props) => (
                <Button {...props} variant="secondary" size="sm" leadingIcon={<CrmIcon name="plus" />}>
                    {text.addParty}
                </Button>
            )}
        >
            {(close) => <AddPartyForm editor={editor} close={close} />}
        </Unfold>
    );
}

function ClearanceForm({ editor, id }: Model & { id: string }) {
    const { release, clearanceError } = editor;
    return (
        <form id={id} className="space-y-4" onSubmit={editor.submitClearance}>
            <FormField
                id={`${id}-justification`}
                label={text.justification}
                hint={text.justificationHelp}
                error={release.errors.justification}
                required
            >
                <Textarea
                    ref={editor.justificationField}
                    value={release.data.justification}
                    onChange={(event) => release.setData('justification', event.target.value)}
                    minLength={20}
                    maxLength={2000}
                />
            </FormField>
            {clearanceError && (
                <Notice tone="danger" role="alert">
                    {clearanceError}
                </Notice>
            )}
        </form>
    );
}

/** Stays open while it saves: neither Escape nor a click outside loses the justification. */
function Clearance({ editor, report }: Model & { report: Report }) {
    const [open, setOpen] = useState(false);
    const { release, prefix } = editor;
    const id = `${prefix}-release`;
    const close = () => {
        if (release.processing) return;
        setOpen(false);
        release.resetAndClearErrors();
    };
    const start = () => {
        editor.startClearance(report.snapshot, () => setOpen(false));
        setOpen(true);
    };
    const footer = (
        <>
            <Button variant="secondary" onClick={close}>
                {text.cancel}
            </Button>
            <Button type="submit" form={id} loading={release.processing}>
                {text.saveClearance}
            </Button>
        </>
    );
    return (
        <>
            <Button size="sm" variant="secondary" disabled={editor.busy} onClick={start}>
                {text.release}
            </Button>
            <Dialog open={open} onClose={close} closeOnBackdrop={false} title={text.release} footer={footer}>
                <ClearanceForm editor={editor} id={id} />
            </Dialog>
        </>
    );
}

function CheckButton({ editor }: Model) {
    if (!editor.state) return null;
    return (
        <Button variant="secondary" size="sm" ref={editor.checkButton} loading={editor.checking} onClick={editor.check}>
            {text.check}
        </Button>
    );
}

type EditorProps = {
    opportunityId: number;
    /** Why the server has just refused to win the opportunity; it stands until the next check. */
    refused?: ConflictBlock | null;
    onChecked?: () => void;
};

function CheckResult({ editor, refused }: Model & Pick<EditorProps, 'refused'>) {
    const report = refused ?? editor.state?.report;
    if (!report) return null;
    const clearance = report.unresolved && report.can_clear && <Clearance editor={editor} report={report} />;
    return (
        <div tabIndex={-1} data-autofocus={refused ? '' : undefined} className="outline-none">
            <ConflictResults report={report} message={refused?.message} action={clearance || undefined} />
        </div>
    );
}

/** The opposing parties of one opportunity, the check for conflicts of interest and its clearance. */
export function ConflictEditor({ opportunityId, refused, onChecked }: EditorProps) {
    const editor = useConflictEditor(opportunityId, onChecked);
    const heading = `${editor.prefix}-title`;
    return (
        <section ref={editor.load} aria-labelledby={heading} className="space-y-3 text-sm text-foreground">
            <div className="flex min-h-8 items-center justify-between gap-3">
                <h3 id={heading} className="font-semibold">
                    {text.details}
                </h3>
                <CheckButton editor={editor} />
            </div>
            {editor.error && (
                <Notice tone="danger" role="alert">
                    {editor.error}
                </Notice>
            )}
            {!editor.state && !editor.error && (
                <p role="status" className="text-foreground-muted">
                    {text.loading}
                </p>
            )}
            {editor.state && <PartyList editor={editor} />}
            {editor.state?.editable && <AddParty editor={editor} />}
            <CheckResult editor={editor} refused={refused} />
        </section>
    );
}
