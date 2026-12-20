import { cn } from '../../ui';

/** Inline pt-BR error announced to assistive technology. Renders nothing without a message. */
export function ErrorText({
    message,
    className,
    ...rest
}: { message?: string; className?: string } & Record<`data-${string}`, boolean>) {
    if (!message) return null;
    return (
        <p {...rest} role="alert" className={cn('text-sm font-medium text-danger', className)}>
            {message}
        </p>
    );
}
