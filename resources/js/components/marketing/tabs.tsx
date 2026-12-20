import { type KeyboardEvent, type ReactNode, useId, useState } from 'react';

import { cn } from '../ui';
import { nextRovingIndex } from '../ui/keyboard';

export type TabDef = { id: string; label: string; text: string };
type Skin = 'dark' | 'light';

type TabsProps = {
    label: string;
    tabs: TabDef[];
    /** Renders the content of the selected tab; only that panel is visible. */
    panel: (id: string) => ReactNode;
    /** Visual skin: `dark` (list on Noite) or `light` (list on Salvia). */
    skin: Skin;
    listClassName?: string;
    panelClassName?: string;
};

/** Arrows (both axes), Home and End move focus and select (automatic activation). */
function onKeyDown(event: KeyboardEvent<HTMLElement>) {
    const tabs = Array.from(event.currentTarget.querySelectorAll<HTMLElement>('[role="tab"]'));
    const current = Math.max(
        tabs.findIndex((tab) => tab === document.activeElement),
        0,
    );
    const key = event.key === 'ArrowRight' ? 'ArrowDown' : event.key === 'ArrowLeft' ? 'ArrowUp' : event.key;
    const next = nextRovingIndex(key, current, tabs.length, 'vertical');
    if (next === null) return;
    event.preventDefault();
    tabs[next].focus();
    tabs[next].click();
}

const slug = (value: string) => value.replace(/[^\w-]/g, '_');
const tabId = (baseId: string, id: string) => `${baseId}-tab-${slug(id)}`;
const panelId = (baseId: string, id: string) => `${baseId}-panel-${slug(id)}`;

function tabClasses(skin: Skin, selected: boolean): string {
    if (skin === 'dark') {
        return cn('border-t border-(--mk-rule-dark) px-1 py-5.5', selected ? 'opacity-100' : 'opacity-80');
    }
    return cn('mb-1.5 rounded-2xl px-5.5 py-5', selected ? 'bg-(--mk-surface)' : 'bg-transparent');
}

function TabLabel({ tab, skin, selected }: { tab: TabDef; skin: Skin; selected: boolean }) {
    const dark = skin === 'dark';
    const dot = selected ? 'bg-(--mk-lime)' : 'bg-(--mk-rule-dark-2)';
    return (
        <>
            <span
                className={cn(
                    'flex items-center gap-3',
                    dark ? 'text-[22px] font-medium' : 'text-[21px] font-semibold',
                )}
            >
                {dark && <span aria-hidden="true" className={cn('size-2 rounded-full', dot)} />}
                {tab.label}
            </span>
            <span className={cn(dark ? 'pl-5 text-base text-(--mk-muted-dark-2)' : 'text-[15px] text-(--mk-muted)')}>
                {tab.text}
            </span>
        </>
    );
}

type TabButtonProps = { tab: TabDef; selected: boolean; skin: Skin; baseId: string; onSelect: () => void };

function TabButton({ tab, selected, skin, baseId, onSelect }: TabButtonProps) {
    return (
        <button
            type="button"
            role="tab"
            id={tabId(baseId, tab.id)}
            aria-selected={selected}
            aria-controls={panelId(baseId, tab.id)}
            tabIndex={selected ? 0 : -1}
            onClick={onSelect}
            className={cn('flex cursor-pointer flex-col gap-1.5 text-left', tabClasses(skin, selected))}
        >
            <TabLabel tab={tab} skin={skin} selected={selected} />
        </button>
    );
}

type PanelsProps = Pick<TabsProps, 'tabs' | 'panel' | 'panelClassName'> & { selected: string; baseId: string };

function TabPanels({ tabs, panel, panelClassName, selected, baseId }: PanelsProps) {
    return (
        <div className="min-w-0 flex-[2.2_1_620px]">
            {tabs.map((tab) => (
                <div
                    key={tab.id}
                    role="tabpanel"
                    id={panelId(baseId, tab.id)}
                    aria-labelledby={tabId(baseId, tab.id)}
                    tabIndex={0}
                    hidden={tab.id !== selected}
                    className={panelClassName}
                >
                    {tab.id === selected && panel(tab.id)}
                </div>
            ))}
        </div>
    );
}

/** Vertical tab list on the left and one visible panel on the right (canvas tab switchers). */
export default function MarketingTabs({ label, tabs, panel, skin, listClassName, panelClassName }: TabsProps) {
    const [selected, setSelected] = useState(tabs[0].id);
    const baseId = useId();
    return (
        <div className="flex flex-wrap items-stretch gap-10">
            <div
                role="tablist"
                aria-label={label}
                aria-orientation="vertical"
                onKeyDown={onKeyDown}
                className={cn('flex flex-[1_1_300px] flex-col', listClassName)}
            >
                {tabs.map((tab) => (
                    <TabButton
                        key={tab.id}
                        tab={tab}
                        selected={tab.id === selected}
                        skin={skin}
                        baseId={baseId}
                        onSelect={() => setSelected(tab.id)}
                    />
                ))}
            </div>
            <TabPanels tabs={tabs} panel={panel} panelClassName={panelClassName} selected={selected} baseId={baseId} />
        </div>
    );
}
