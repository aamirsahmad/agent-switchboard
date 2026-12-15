<script lang="ts">
	import { useMessageScroller, useMessageScrollerScrollable } from '#lib/components/ui/message-scroller/index.js';
	import { savedScrollMargin } from '#lib/scroll-position.js';

	// Gives the parent the command that goes to the end of the messages and
	// follows new messages again. Put this component in the scroller provider.
	let { toEnd = $bindable(), toMessage = $bindable(), atEnd = $bindable(true), viewport }: {
		toEnd?: () => void;
		toMessage?: (id: string, offset?: number) => void;
		atEnd?: boolean;
		viewport?: HTMLElement | null;
	} = $props();
	const scroller = useMessageScroller();
	const scrollable = useMessageScrollerScrollable();
	toEnd = () => scroller.scrollToEnd();
	toMessage = (id, offset = 0) => {
		const content = viewport?.querySelector('[data-slot="message-scroller-content"]');
		const padding = content ? parseFloat(getComputedStyle(content).paddingBlockStart) || 0 : 0;
		scroller.scrollToMessage(id, { behavior: 'instant', scrollMargin: savedScrollMargin(offset, padding) });
	};
	$effect(() => { atEnd = !scrollable.end; });
</script>
