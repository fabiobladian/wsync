-- Studio's HTTP allowlist can require a bare localhost on the default port.
return function(host: string, port: number): string
	return if host == "localhost" and port == 80 then host else `{host}:{port}`
end
