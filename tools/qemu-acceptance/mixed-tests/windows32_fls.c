#define API __declspec(dllimport) __stdcall
API unsigned FlsAlloc(void*); API int FlsFree(unsigned); API unsigned FlsGetValue(unsigned); API int FlsSetValue(unsigned,unsigned); API void ExitProcess(unsigned); API unsigned GetLastError(void);
void mainCRTStartup(void){unsigned i=FlsAlloc(0);if(i==~0u||!FlsSetValue(i,123)||FlsGetValue(i)!=123)ExitProcess(1);if(!FlsFree(i)||FlsGetValue(i)!=0||GetLastError()!=87)ExitProcess(2);unsigned j=FlsAlloc(0);if(j!=i||FlsGetValue(j)!=0)ExitProcess(3);ExitProcess(0);}
