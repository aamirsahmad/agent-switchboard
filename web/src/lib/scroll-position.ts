/** MessageScroller subtracts content padding itself; saved offsets are viewport-relative. */
export function savedScrollMargin(offset: number, padding: number): number {
	return offset - padding;
}
