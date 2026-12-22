import { cn } from '../ui/cn';
import { Room } from './rooms';

type ErrorLineProps = { words: string | null; id?: string; className?: string };

/** The words of a refusal. They open their own room next to what was refused. */
export function ErrorLine({ words, id, className }: ErrorLineProps) {
    if (!words) return null;
    return (
        <Room>
            <p id={id} role="alert" className={cn('text-[0.8125rem] leading-5 text-danger', className)}>
                {words}
            </p>
        </Room>
    );
}
