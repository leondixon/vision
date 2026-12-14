<script lang="ts">
  interface Props {
    onSelectMember?: (name: string) => void;
  }
  let { onSelectMember }: Props = $props();
  void onSelectMember;
</script>

<div>Loading board...</div>
