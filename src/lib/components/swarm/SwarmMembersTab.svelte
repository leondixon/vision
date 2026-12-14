<script lang="ts">
  interface Props {
    highlightedMember?: string | null;
    onJumpToBoard?: (member: string) => void;
  }
  let { highlightedMember = null, onJumpToBoard }: Props = $props();
  void highlightedMember;
  void onJumpToBoard;
</script>

<div>Loading members...</div>
