import { assistantText as text } from '../../i18n/assistente';
import { Lively } from '../motion';
import { cn } from '../ui/cn';
import { Room } from './rooms';

type ChipsProps = {
    items: readonly string[];
    onPick: (words: string) => void;
    className: string;
};

/** Things worth asking here. They fill the field; the person still sends. */
export function SuggestionChips({ items, onPick, className }: ChipsProps) {
    return (
        <Lively aria-label={text.composer.suggestions} className={cn('relative flex gap-1.5', className)}>
            {items.map((words) => (
                <li key={words} className="list-none">
                    <button
                        type="button"
                        onClick={() => onPick(words)}
                        className="ax-pill-clear ax-focus-ring h-8 cursor-pointer rounded-full px-3.5 text-[0.8125rem] whitespace-nowrap text-foreground"
                    >
                        {words}
                    </button>
                </li>
            ))}
        </Lively>
    );
}

type SuggestionsProps = Omit<ChipsProps, 'className'> & {
    /** One row that scrolls sideways, so the tasks above keep their space. */
    oneRow: boolean;
};

/** Three suggestions over the composer of the panel. */
export function Suggestions({ oneRow, ...chips }: SuggestionsProps) {
    return (
        <Room className="pb-2.5">
            <div className={cn(oneRow && 'ax-assistant-chips')}>
                <SuggestionChips {...chips} className={oneRow ? 'w-max' : 'flex-wrap'} />
            </div>
        </Room>
    );
}
