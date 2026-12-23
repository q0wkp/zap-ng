Appends a note to the memory of the SSH host this terminal is connected to. The memory is a text file the user keeps for that host; its content is given to you as context in every session on the host.

Call this tool ONLY when the user explicitly asks you to remember, save or note something for this host or machine (for example "remember that …", "记住 …", "note that for this machine"). Never call it on your own initiative: not to record what you learned or did, not at the end of a task, not because something seems worth keeping.

Never write passwords, tokens, API keys, private keys or other secrets, even when asked; tell the user that secrets do not go into the memory.

Write the note as one short, self-contained statement in the user's language. The tool only appends; the user changes or removes notes in the file. It fails when the terminal is not in an SSH session of a host with a memory; tell the user so instead of retrying.
