import { conflictText as text } from '../../i18n/crm';
import { Button } from '../ui';
import { CrmField, crmButton, crmField } from './Fields';
import { ConflictResults } from './OpportunityConflicts';
import { type ConflictEditorModel, useConflictEditor } from './useConflictEditor';

type Model = { editor: ConflictEditorModel };

function PartyList({ editor }: Model) {
    const { state, busy } = editor;
    if (!state) return null;
    if (!state.parties.length) return <p className="text-foreground-muted">{text.emptyParties}</p>;
    return (
        <ul className="space-y-2">
            {state.parties.map((party) => (
                <li key={party.id} className="flex flex-wrap items-baseline justify-between gap-x-2">
                    <span>
                        {party.name}
                        {party.has_document && (
                            <span className="block text-xs text-foreground-muted">{text.documentSaved}</span>
                        )}
                    </span>
                    {state.editable && (
                        <button
                            type="button"
                            className="ax-focus-ring min-h-8 rounded-sm text-foreground underline underline-offset-2 disabled:opacity-55"
                            aria-label={text.remove(party.name)}
                            disabled={busy}
                            onClick={() => editor.act('delete', `${editor.partyPath}/${party.id}`)}
                        >
                            {text.remove(party.name)}
                        </button>
                    )}
                </li>
            ))}
        </ul>
    );
}

function AddPartyForm({ editor }: Model) {
    const { add, prefix } = editor;
    const nameId = `${prefix}-name`;
    const documentId = `${prefix}-document`;
    return (
        <form className="space-y-2" onSubmit={editor.addParty}>
            <CrmField id={nameId} label={text.name} error={add.errors.party_name}>
                <input
                    id={nameId}
                    className={crmField}
                    value={add.data.party_name}
                    onChange={(e) => add.setData('party_name', e.target.value)}
                    required
                    maxLength={255}
                    aria-invalid={Boolean(add.errors.party_name)}
                    aria-describedby={add.errors.party_name ? `${nameId}-error` : undefined}
                />
            </CrmField>
            <CrmField id={documentId} label={text.document} error={add.errors.document}>
                <input
                    id={documentId}
                    className={crmField}
                    value={add.data.document}
                    onChange={(e) => add.setData('document', e.target.value)}
                    maxLength={24}
                    inputMode="numeric"
                    autoComplete="off"
                    aria-invalid={Boolean(add.errors.document)}
                    aria-describedby={add.errors.document ? `${documentId}-error` : undefined}
                />
            </CrmField>
            <div className="flex flex-wrap gap-2">
                <button type="submit" className={crmButton} disabled={editor.busy}>
                    {text.add}
                </button>
            </div>
        </form>
    );
}

function JustificationField({ editor }: Model) {
    const { release, prefix } = editor;
    const id = `${prefix}-justification`;
    const describedBy = [`${prefix}-help`, release.errors.justification && `${id}-error`].filter(Boolean).join(' ');
    return (
        <CrmField id={id} label={text.justification} error={release.errors.justification}>
            <p id={`${prefix}-help`} className="text-sm text-foreground-muted">
                {text.justificationHelp}
            </p>
            <textarea
                ref={editor.justificationField}
                id={id}
                className={crmField}
                value={release.data.justification}
                onChange={(e) => release.setData('justification', e.target.value)}
                minLength={20}
                maxLength={2000}
                rows={4}
                required
                aria-invalid={Boolean(release.errors.justification)}
                aria-describedby={describedBy}
            />
        </CrmField>
    );
}

/** Native modal: opened synchronously so focus lands on the justification; Escape is blocked while saving. */
function ClearanceDialog({ editor }: Model) {
    const { release, prefix, dialog, busy } = editor;
    return (
        <dialog
            ref={dialog}
            aria-labelledby={`${prefix}-release-title`}
            className="m-auto w-[calc(100%-2rem)] max-w-md overflow-auto overscroll-contain rounded-panel border border-border bg-surface p-5 text-foreground shadow-elev-3 backdrop:overflow-hidden backdrop:bg-black/60"
            onCancel={(event) => {
                if (release.processing) event.preventDefault();
            }}
            onClose={() => release.resetAndClearErrors()}
        >
            <h1 id={`${prefix}-release-title`} className="mb-4 font-serif text-2xl leading-tight text-foreground">
                {text.release}
            </h1>
            <form className="space-y-3" onSubmit={editor.submitClearance}>
                <JustificationField editor={editor} />
                {editor.clearanceError && (
                    <p role="alert" className="font-medium text-danger">
                        {editor.clearanceError}
                    </p>
                )}
                <div className="flex flex-wrap justify-end gap-2">
                    <Button variant="ghost" disabled={busy} onClick={() => dialog.current?.close()}>
                        {text.cancel}
                    </Button>
                    <button type="submit" className={crmButton} disabled={busy}>
                        {text.saveClearance}
                    </button>
                </div>
            </form>
        </dialog>
    );
}

function EditorBody({ editor }: Model) {
    const { state, busy } = editor;
    if (!state) return null;
    const report = state.report;
    return (
        <>
            <PartyList editor={editor} />
            {state.editable && <AddPartyForm editor={editor} />}
            <button type="button" className={crmButton} ref={editor.checkButton} disabled={busy} onClick={editor.check}>
                {text.check}
            </button>
            {report && <ConflictResults report={report} />}
            {report?.unresolved && report.can_clear && (
                <button type="button" className={crmButton} disabled={busy} onClick={editor.openClearance}>
                    {text.release}
                </button>
            )}
        </>
    );
}

export function ConflictEditor({ opportunityId, onChecked }: { opportunityId: number; onChecked?: () => void }) {
    const editor = useConflictEditor(opportunityId, onChecked);
    return (
        <div ref={editor.load} className="space-y-3 pt-2 text-sm text-foreground">
            {editor.error && (
                <p role="alert" className="font-medium text-danger">
                    {editor.error}
                </p>
            )}
            {!editor.state && !editor.error && <p role="status">{text.loading}</p>}
            <EditorBody editor={editor} />
            <ClearanceDialog editor={editor} />
        </div>
    );
}
