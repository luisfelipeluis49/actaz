import { Head } from '@inertiajs/react';

import { EditorList, NewEntryButton } from '../../../../components/crm/editor/EditorList';
import { type Editor, useEditor } from '../../../../components/crm/editor/useEditor';
import { CrmIcon } from '../../../../components/crm/icons';
import {
    type ProposalTemplate,
    TemplateEditor,
    type TemplateEntry,
} from '../../../../components/crm/proposals/TemplateEditor';
import type { Terms } from '../../../../components/crm/proposals/types';
import { SplitView } from '../../../../components/crm/SplitView';
import { EmptyState } from '../../../../components/ui';
import { practiceAreas } from '../../../../i18n/crm';
import { feeModes, templateText as text } from '../../../../i18n/proposals';
import ErpLayout from '../../../../layouts/ErpLayout';

type Props = { firm: { name: string }; templates: ProposalTemplate[]; default_terms: Terms };

function entryOf(template: ProposalTemplate): TemplateEntry {
    const { name, practice_area: area, terms } = template;
    const mode = terms.fee.mode ? feeModes[terms.fee.mode] : text.noMode;
    const where = area ? practiceAreas[area as keyof typeof practiceAreas] : text.allAreas;
    return { ...template, title: name, note: `${where}, ${mode.toLocaleLowerCase('pt-BR')}` };
}

const entriesOf = ({ props }: { props: object }) => (props as Props).templates.map(entryOf);

type WorkbenchProps = { editor: Editor<TemplateEntry>; initial: Terms };

function Workbench({ editor, initial }: WorkbenchProps) {
    const { current } = editor;
    const list = <EditorList label={text.list} icon="documentos" editor={editor} newLabel={text.unnamed} />;
    return (
        <SplitView list={list}>
            <TemplateEditor
                key={editor.keyOf(current)}
                template={current}
                initial={initial}
                editor={editor}
                entriesOf={entriesOf}
            />
        </SplitView>
    );
}

export default function Templates({ firm, templates, default_terms }: Props) {
    const editor = useEditor(templates.map(entryOf));
    return (
        <ErpLayout
            firmName={firm.name}
            title={text.title}
            description={<p>{text.summary(templates.length)}</p>}
            actions={
                <NewEntryButton unsaved={editor.unsaved} disabled={editor.isNew} onClick={editor.start}>
                    {text.add}
                </NewEntryButton>
            }
        >
            <Head title={text.title} />
            {editor.current || editor.isNew ? (
                <Workbench editor={editor} initial={default_terms} />
            ) : (
                <EmptyState icon={<CrmIcon name="documentos" className="size-5" />} title={text.none}>
                    {text.noneHint}
                </EmptyState>
            )}
        </ErpLayout>
    );
}
