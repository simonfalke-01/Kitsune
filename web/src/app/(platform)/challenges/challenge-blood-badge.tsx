import { cx } from '@/components/ui/styles';

export type BloodPlace = 1 | 2 | 3;

const medalClasses: Record<BloodPlace, string> = {
  1: 'bg-medal-gold',
  2: 'bg-medal-silver',
  3: 'bg-medal-bronze'
};

export const bloodLabels: Record<BloodPlace, string> = {
  1: 'First blood',
  2: 'Second blood',
  3: 'Third blood'
};

interface BloodBadgeProps {
  className?: string;
  /** Visible label beside the badge is omitted, so the place is announced from this text. */
  label?: string;
  place: BloodPlace;
}

/** Gold, silver, or bronze circle carrying its place, so placement never depends on colour alone. */
export function BloodBadge({ className, label, place }: BloodBadgeProps) {
  return (
    <span
      className={cx(
        'inline-flex size-4 shrink-0 items-center justify-center rounded-full text-xs leading-none font-bold tabular-nums text-on-medal',
        medalClasses[place],
        className
      )}
      role={label ? 'img' : undefined}
      aria-label={label}
      aria-hidden={label ? undefined : true}
    >
      {place}
    </span>
  );
}
