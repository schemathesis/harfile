from datetime import datetime
from os import PathLike
from types import TracebackType
from typing import IO, Any

from typing_extensions import Self

HAR_VERSION: str
__version__: str

class Creator:
    __match_args__ = (
        "name",
        "version",
        "comment",
    )
    name: str
    version: str
    comment: str | None
    def __init__(
        self,
        name: str,
        version: str,
        comment: str | None = None,
    ) -> None: ...
    def asdict(self) -> dict[str, Any]: ...

class Browser:
    __match_args__ = (
        "name",
        "version",
        "comment",
    )
    name: str
    version: str
    comment: str | None
    def __init__(
        self,
        name: str,
        version: str,
        comment: str | None = None,
    ) -> None: ...
    def asdict(self) -> dict[str, Any]: ...

class Cache:
    __match_args__ = (
        "beforeRequest",
        "afterRequest",
        "comment",
    )
    beforeRequest: CacheEntry | None
    afterRequest: CacheEntry | None
    comment: str | None
    def __init__(
        self,
        beforeRequest: CacheEntry | None = None,
        afterRequest: CacheEntry | None = None,
        comment: str | None = None,
    ) -> None: ...
    def asdict(self) -> dict[str, Any]: ...

class CacheEntry:
    __match_args__ = (
        "expires",
        "lastAccess",
        "eTag",
        "hitCount",
        "comment",
    )
    expires: str
    lastAccess: str
    eTag: str
    hitCount: int
    comment: str | None
    def __init__(
        self,
        expires: str,
        lastAccess: str,
        eTag: str,
        hitCount: int,
        comment: str | None = None,
    ) -> None: ...
    def asdict(self) -> dict[str, Any]: ...

class Request:
    __match_args__ = (
        "method",
        "url",
        "httpVersion",
        "cookies",
        "headers",
        "queryString",
        "postData",
        "headersSize",
        "bodySize",
        "comment",
    )
    method: str
    url: str
    httpVersion: str
    cookies: list[Cookie]
    headers: list[Record]
    queryString: list[Record]
    postData: PostData | None
    headersSize: int
    bodySize: int
    comment: str | None
    def __init__(
        self,
        method: str,
        url: str,
        httpVersion: str,
        cookies: list[Cookie] = ...,
        headers: list[Record] = ...,
        queryString: list[Record] = ...,
        postData: PostData | None = None,
        headersSize: int = -1,
        bodySize: int = -1,
        comment: str | None = None,
    ) -> None: ...
    def asdict(self) -> dict[str, Any]: ...

class Cookie:
    __match_args__ = (
        "name",
        "value",
        "path",
        "domain",
        "expires",
        "httpOnly",
        "secure",
        "comment",
    )
    name: str
    value: str
    path: str | None
    domain: str | None
    expires: str | None
    httpOnly: bool | None
    secure: bool | None
    comment: str | None
    def __init__(
        self,
        name: str,
        value: str,
        path: str | None = None,
        domain: str | None = None,
        expires: str | None = None,
        httpOnly: bool | None = None,
        secure: bool | None = None,
        comment: str | None = None,
    ) -> None: ...
    def asdict(self) -> dict[str, Any]: ...

class Record:
    __match_args__ = (
        "name",
        "value",
        "comment",
    )
    name: str
    value: str
    comment: str | None
    def __init__(
        self,
        name: str,
        value: str,
        comment: str | None = None,
    ) -> None: ...
    def asdict(self) -> dict[str, Any]: ...

class PostData:
    __match_args__ = (
        "mimeType",
        "params",
        "text",
        "comment",
    )
    mimeType: str
    params: list[PostParameter] | None
    text: str | None
    comment: str | None
    def __init__(
        self,
        mimeType: str,
        params: list[PostParameter] | None = None,
        text: str | None = None,
        comment: str | None = None,
    ) -> None: ...
    def asdict(self) -> dict[str, Any]: ...

class PostParameter:
    __match_args__ = (
        "name",
        "value",
        "fileName",
        "contentType",
        "comment",
    )
    name: str
    value: str | None
    fileName: str | None
    contentType: str | None
    comment: str | None
    def __init__(
        self,
        name: str,
        value: str | None = None,
        fileName: str | None = None,
        contentType: str | None = None,
        comment: str | None = None,
    ) -> None: ...
    def asdict(self) -> dict[str, Any]: ...

class Content:
    __match_args__ = (
        "size",
        "compression",
        "mimeType",
        "text",
        "encoding",
        "comment",
    )
    size: int
    compression: int | float | None
    mimeType: str
    text: str | None
    encoding: str | None
    comment: str | None
    def __init__(
        self,
        size: int = 0,
        compression: int | float | None = None,
        mimeType: str = "",
        text: str | None = None,
        encoding: str | None = None,
        comment: str | None = None,
    ) -> None: ...
    def asdict(self) -> dict[str, Any]: ...

class Response:
    __match_args__ = (
        "status",
        "statusText",
        "httpVersion",
        "cookies",
        "headers",
        "content",
        "redirectURL",
        "headersSize",
        "bodySize",
        "comment",
    )
    status: int
    statusText: str
    httpVersion: str
    cookies: list[Cookie]
    headers: list[Record]
    content: Content
    redirectURL: str
    headersSize: int
    bodySize: int
    comment: str | None
    def __init__(
        self,
        status: int,
        statusText: str,
        httpVersion: str,
        cookies: list[Cookie] = ...,
        headers: list[Record] = ...,
        content: Content = ...,
        redirectURL: str = "",
        headersSize: int = -1,
        bodySize: int = -1,
        comment: str | None = None,
    ) -> None: ...
    def asdict(self) -> dict[str, Any]: ...

class Timings:
    __match_args__ = (
        "send",
        "wait",
        "receive",
        "blocked",
        "dns",
        "connect",
        "ssl",
        "comment",
    )
    send: int | float
    wait: int | float
    receive: int | float
    blocked: int | float
    dns: int | float
    connect: int | float
    ssl: int | float
    comment: str | None
    def __init__(
        self,
        send: int | float,
        wait: int | float,
        receive: int | float,
        blocked: int | float = -1,
        dns: int | float = -1,
        connect: int | float = -1,
        ssl: int | float = -1,
        comment: str | None = None,
    ) -> None: ...
    def asdict(self) -> dict[str, Any]: ...

class HarFile:
    closed: bool

    def __init__(
        self,
        fd: IO[str],
        *,
        creator: Creator | None = None,
        browser: Browser | None = None,
        comment: str | None = None,
    ) -> None: ...
    @classmethod
    def open(
        cls,
        name_or_fd: str | PathLike[str] | IO[str],
        *,
        creator: Creator | None = None,
        browser: Browser | None = None,
        comment: str | None = None,
    ) -> Self:
        """Open a HAR file for writing."""
    def close(self) -> None:
        """Close the HAR file."""
    def flush(self) -> None: ...
    def __enter__(self) -> Self: ...
    def __exit__(
        self,
        type: type[BaseException] | None,
        value: BaseException | None,
        traceback: TracebackType | None,
    ) -> None: ...
    def add_entry(
        self,
        *,
        startedDateTime: datetime | str,
        time: int | float,
        request: Request,
        response: Response,
        timings: Timings,
        cache: Cache | None = None,
        serverIPAddress: str | None = None,
        connection: str | None = None,
        comment: str | None = None,
    ) -> None:
        """Add an HTTP request to the HAR file."""
