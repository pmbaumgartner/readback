# Review the salt marsh guide

Both readers open [A field guide to the salt marsh](field-guide.md). Try a suggestion, answer a question or edit a paragraph in a practice copy. You can do all three without an agent.

## Open the guide

In a terminal, run `readback read "$(readback tour)"`. In Desktop, choose **Take the tour** in the empty window or shortcut help.

To compare both readers on the same computer, create the practice copy **once** and open that path twice.

```sh
guide=$(readback tour)
readback open "$guide"
readback read "$guide"
```

Both readers now show the same file. Save a change in one and look for it in the other. Running `readback tour` again replaces the practice copy, including your comments. On Desktop, **Take the tour** returns to an open tour tab or starts fresh if you closed it.

## Try the same actions in both readers

| In the guide | Terminal | Desktop |
| --- | --- | --- |
| Change “a while” to “ten minutes” | Press `.`, then `a`. The next discussion opens automatically | Click the marked words and choose **Accept** |
| Undo the decision | Press `u` | Press **Cmd+Z** on Mac or **Ctrl+Z** on Linux |
| Compare the two versions | Press `p` | Choose **Original** or **Proposed result** from **View** |
| Answer the question about 80 birds | Press `.` to reach the question, then `c`, type your answer and press **Enter** | Click the question and choose **Reply**, then save |
| Check off the gate key | Select the task with `j` or `k` and press **Shift+T** | Click its checkbox |

Return to **Original** in the terminal or **Changes** in Desktop to keep reviewing. In Desktop you can also choose **Accept with edits** to try a different time limit, or **Request revision** to ask for another suggestion.

## Leave a comment

Find the paragraph about seeing the same flock through two gaps in the reeds.

- In the terminal, press `c` on that paragraph. Type “Explain how to avoid counting the flock twice” and press **Enter**.
- On Desktop, select the passage, choose **Comment** and save your request.

For a question, start with `Q:` or choose **Question** on Desktop. Try “Q: Where was the observer standing?”

## Work with an agent

After [agent setup](agents.md), ask your agent to open the Readback tour. If you've already made notes, give it the path to your existing copy instead. Finish the three suggested edits and ask the agent to address your saved feedback.

In the terminal, press `s` to preview and `y` to copy your message. Paste it into chat. In Desktop, choose **Send feedback** and send to a waiting session or copy the message. Keep the guide open to review the reply.

Approve in chat or explicitly approve a waiting Desktop review. Closing a reader never sends feedback or approves the document.
