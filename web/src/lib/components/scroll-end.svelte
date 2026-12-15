<script lang="ts">
	import { useMessageScroller } from '#lib/components/ui/message-scroller/index.js';

	// Gives the parent the command that goes to the end of the messages and
	// follows new messages again. Put this component in the scroller provider.
	let { toEnd = $bindable() }: { toEnd?: () => void } = $props();
	const scroller = useMessageScroller();
	toEnd = () => scroller.scrollToEnd();
</script>
